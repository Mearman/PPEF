//! Calls into JavaScript and the conversion of values across the boundary.

use js_sys::{Array, Function, Object, Promise, Reflect};
use serde::Serialize;
use serde::de::DeserializeOwned;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;

use crate::host::{HostError, HostResult};

/// The message a failed run records: an `Error`'s own message, otherwise the thrown value as a string.
pub(crate) fn message(thrown: &JsValue) -> String {
    match thrown.dyn_ref::<js_sys::Error>() {
        Some(error) => String::from(error.message()),
        None => thrown.as_string().unwrap_or_else(|| {
            js_sys::JSON::stringify(thrown)
                .ok()
                .and_then(|text| text.as_string())
                .unwrap_or_else(|| format!("{thrown:?}"))
        }),
    }
}

pub(crate) fn host_error(thrown: JsValue) -> HostError {
    HostError(message(&thrown))
}

/// A JavaScript `Error` carrying `reason`.
pub(crate) fn error(reason: impl std::fmt::Display) -> JsValue {
    js_sys::Error::new(&reason.to_string()).into()
}

/// The property `name` of `target`; `undefined` when `target` has no properties.
pub(crate) fn get(target: &JsValue, name: &str) -> JsValue {
    Reflect::get(target, &JsValue::from_str(name)).unwrap_or(JsValue::UNDEFINED)
}

pub(crate) fn set(target: &JsValue, name: &str, value: &JsValue) {
    // Only fails when `target` is not an object, which no caller passes.
    let _ = Reflect::set(target, &JsValue::from_str(name), value);
}

/// A plain object with the given properties.
pub(crate) fn object(properties: &[(&str, JsValue)]) -> JsValue {
    let object: JsValue = Object::new().into();
    for (name, value) in properties {
        set(&object, name, value);
    }
    object
}

/// The function property `name` of `target`.
pub(crate) fn function(target: &JsValue, name: &str) -> HostResult<Function> {
    get(target, name)
        .dyn_into::<Function>()
        .map_err(|_| HostError(format!("{name} is not a function")))
}

/// `target.name(...arguments)`.
pub(crate) fn call(target: &JsValue, name: &str, arguments: &[JsValue]) -> HostResult<JsValue> {
    let list: Array = arguments.iter().collect();
    Reflect::apply(&function(target, name)?, target, &list).map_err(host_error)
}

/// The value itself, or what it resolves to when it is a promise.
pub(crate) async fn settle(value: JsValue) -> HostResult<JsValue> {
    JsFuture::from(Promise::resolve(&value))
        .await
        .map_err(host_error)
}

/// A global by name.
pub(crate) fn global(name: &str) -> Option<JsValue> {
    let value = get(&js_sys::global(), name);
    (!value.is_undefined() && !value.is_null()).then_some(value)
}

/// Node's `process`, absent in browsers.
pub(crate) fn process() -> Option<JsValue> {
    global("process").filter(|process| get(process, "getBuiltinModule").is_function())
}

/// A Node builtin module, such as `node:fs`.
///
/// # Errors
/// Outside Node.
pub(crate) fn builtin(name: &str) -> HostResult<JsValue> {
    let process =
        process().ok_or_else(|| HostError(format!("{name} is only available in Node")))?;
    call(&process, "getBuiltinModule", &[name.into()])
}

/// The plain JavaScript form of a Rust value: maps become objects and absent values `null`, and non-finite numbers are kept.
pub(crate) fn to_js<T: Serialize + ?Sized>(value: &T) -> Result<JsValue, JsValue> {
    let serializer = serde_wasm_bindgen::Serializer::new()
        .serialize_maps_as_objects(true)
        .serialize_missing_as_null(true);
    value.serialize(&serializer).map_err(error)
}

/// [`to_js`] with the TypeScript type of the caller's choosing.
pub(crate) fn typed<J: JsCast, T: Serialize + ?Sized>(value: &T) -> Result<J, JsValue> {
    Ok(to_js(value)?.unchecked_into())
}

/// The JSON text of a value, as `JSON.stringify` writes it; `None` when it has none.
pub(crate) fn json_text(value: &JsValue) -> Option<String> {
    js_sys::JSON::stringify(value).ok()?.as_string()
}

/// A Rust value read from the JSON form of a JavaScript one, so that functions and `undefined` properties are ignored as `JSON.stringify` ignores them.
pub(crate) fn from_js<T: DeserializeOwned>(value: &JsValue) -> Result<T, JsValue> {
    let text = json_text(value).unwrap_or_else(|| "null".to_owned());
    serde_json::from_str(&text).map_err(error)
}

/// [`from_js`] for an argument the caller may omit.
pub(crate) fn optional<T: DeserializeOwned + Default>(
    value: Option<impl Into<JsValue>>,
) -> Result<T, JsValue> {
    match value.map(Into::into) {
        Some(value) if !value.is_undefined() && !value.is_null() => from_js(&value),
        _ => Ok(T::default()),
    }
}

pub(crate) fn list<T: DeserializeOwned>(
    values: impl IntoIterator<Item = impl Into<JsValue>>,
) -> Result<Vec<T>, JsValue> {
    values
        .into_iter()
        .map(|value| from_js(&value.into()))
        .collect()
}

pub(crate) fn typed_list<J: JsCast, T: Serialize>(
    values: impl IntoIterator<Item = T>,
) -> Result<Vec<J>, JsValue> {
    values.into_iter().map(|value| typed(&value)).collect()
}
