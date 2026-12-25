//! Calling Python from the core's futures: coroutines run on one asyncio event loop on a background thread, and the calling thread drives the core while staying responsive to signals.

use std::future::Future;
use std::pin::pin;
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};
use std::time::Duration;

use crate::host::{HostError, HostResult};
use futures::channel::oneshot;
use pyo3::exceptions::PyRuntimeError;
use pyo3::prelude::*;
use pyo3::sync::MutexExt;
use pyo3::types::{PyCFunction, PyDict, PyTuple};

use super::value::host_error;

/// How often a blocked call returns to the interpreter to deliver signals such as Ctrl-C.
const SIGNAL_INTERVAL: Duration = Duration::from_millis(50);

struct Unpark(Thread);

impl Wake for Unpark {
    fn wake(self: Arc<Self>) {
        self.0.unpark();
    }
}

/// Drive `future` to completion on this thread, releasing the interpreter while it waits.
///
/// # Errors
/// The exception a signal handler raises while waiting, or `RuntimeError` when called from a coroutine that `ppef` itself is running, which would never finish.
pub fn block_on<F: Future>(py: Python<'_>, future: F) -> PyResult<F::Output> {
    if on_loop_thread(py)? {
        return Err(PyRuntimeError::new_err(
            "ppef cannot be called from an async subject or case that ppef is running",
        ));
    }
    let waker = Waker::from(Arc::new(Unpark(thread::current())));
    let mut context = Context::from_waker(&waker);
    let mut future = pin!(future);
    loop {
        if let Poll::Ready(output) = future.as_mut().poll(&mut context) {
            return Ok(output);
        }
        py.detach(|| thread::park_timeout(SIGNAL_INTERVAL));
        py.check_signals()?;
    }
}

/// The background event loop of one process.
struct EventLoop {
    process: u32,
    event_loop: Py<PyAny>,
    thread: Py<PyAny>,
}

static EVENT_LOOP: Mutex<Option<EventLoop>> = Mutex::new(None);

fn on_loop_thread(py: Python<'_>) -> PyResult<bool> {
    let thread = {
        let held = EVENT_LOOP.lock_py_attached(py);
        match held.as_ref().ok().and_then(|held| held.as_ref()) {
            Some(running) if running.process == std::process::id() => running.thread.clone_ref(py),
            _ => return Ok(false),
        }
    };
    let current = py.import("threading")?.call_method0("current_thread")?;
    Ok(current.is(thread.bind(py)))
}

/// The event loop, started on first use. A forked child starts its own, because threads do not survive a fork.
fn event_loop(py: Python<'_>) -> PyResult<Py<PyAny>> {
    let process = std::process::id();
    let poisoned = || PyRuntimeError::new_err("the ppef event loop lock is poisoned");
    if let Some(running) = EVENT_LOOP
        .lock_py_attached(py)
        .map_err(|_| poisoned())?
        .as_ref()
        && running.process == process
    {
        return Ok(running.event_loop.clone_ref(py));
    }
    let event_loop = py.import("asyncio")?.call_method0("new_event_loop")?;
    let options = PyDict::new(py);
    options.set_item("target", event_loop.getattr("run_forever")?)?;
    options.set_item("name", "ppef-event-loop")?;
    options.set_item("daemon", true)?;
    let thread = py
        .import("threading")?
        .call_method("Thread", (), Some(&options))?;
    thread.call_method0("start")?;
    *EVENT_LOOP.lock_py_attached(py).map_err(|_| poisoned())? = Some(EventLoop {
        process,
        event_loop: event_loop.clone().unbind(),
        thread: thread.unbind(),
    });
    Ok(event_loop.unbind())
}

/// Cancels a submitted coroutine that is no longer awaited, as after a timeout.
struct Cancel(Py<PyAny>);

impl Drop for Cancel {
    fn drop(&mut self) {
        Python::attach(|py| {
            // Cancelling a finished future does nothing.
            if let Err(error) = self.0.call_method0(py, "cancel") {
                error.print(py);
            }
        });
    }
}

/// The result of a call into Python: `returned` itself, or what awaiting it on the event loop gives.
///
/// # Errors
/// The exception of the call or of the coroutine.
pub async fn settle(returned: HostResult<Py<PyAny>>) -> HostResult<Py<PyAny>> {
    let returned = returned?;
    let submitted = Python::attach(|py| -> PyResult<_> {
        let awaitable: bool = py
            .import("inspect")?
            .call_method1("isawaitable", (&returned,))?
            .extract()?;
        if !awaitable {
            return Ok(None);
        }
        let future = py
            .import("asyncio")?
            .call_method1("run_coroutine_threadsafe", (&returned, event_loop(py)?))?;
        let (done, finished) = oneshot::channel::<()>();
        let done = Mutex::new(Some(done));
        let notify = PyCFunction::new_closure(
            py,
            None,
            None,
            move |_: &Bound<'_, PyTuple>, _: Option<&Bound<'_, PyDict>>| {
                if let Ok(mut held) = done.lock()
                    && let Some(done) = held.take()
                {
                    // The receiver is gone when the run was abandoned, which needs no action.
                    let _ = done.send(());
                }
            },
        )?;
        future.call_method1("add_done_callback", (notify,))?;
        Ok(Some((future.unbind(), finished)))
    })
    .map_err(|error| Python::attach(|py| host_error(py, error)))?;
    let Some((future, finished)) = submitted else {
        return Ok(returned);
    };
    let guard = Cancel(future);
    finished
        .await
        .map_err(|_| HostError("the coroutine was abandoned by its event loop".to_owned()))?;
    Python::attach(|py| {
        guard
            .0
            .call_method0(py, "result")
            .map_err(|error| host_error(py, error))
    })
}
