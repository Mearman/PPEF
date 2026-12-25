//! Argument and return types that carry a precise type hint into the generated stubs, built from Rust constants.

use pyo3::inspect::{PyStaticConstant, PyStaticExpr};
use pyo3::prelude::*;
use pyo3::{type_hint_identifier, type_hint_subscript, type_hint_union};

const ANY: PyStaticExpr = type_hint_identifier!("typing", "Any");
const STR: PyStaticExpr = type_hint_identifier!("builtins", "str");
const DICT: PyStaticExpr =
    type_hint_subscript!(type_hint_identifier!("builtins", "dict"), STR, ANY);
const LIST_OF_DICT: PyStaticExpr =
    type_hint_subscript!(type_hint_identifier!("builtins", "list"), DICT);
const CALLABLE: PyStaticExpr = type_hint_subscript!(
    type_hint_identifier!("collections.abc", "Callable"),
    PyStaticExpr::Constant {
        value: PyStaticConstant::Ellipsis
    },
    ANY
);
const PATH: PyStaticExpr = type_hint_union!(
    STR,
    type_hint_subscript!(type_hint_identifier!("os", "PathLike"), STR)
);

macro_rules! hinted {
    ($(#[$meta:meta])* $name:ident, $hint:expr) => {
        $(#[$meta])*
        pub struct $name(pub Py<PyAny>);

        impl<'py> FromPyObject<'_, 'py> for $name {
            type Error = PyErr;

            const INPUT_TYPE: PyStaticExpr = $hint;

            fn extract(object: pyo3::Borrowed<'_, 'py, PyAny>) -> PyResult<Self> {
                Ok(Self(object.to_owned().unbind()))
            }
        }

        impl<'py> IntoPyObject<'py> for $name {
            type Target = PyAny;
            type Output = Bound<'py, PyAny>;
            type Error = std::convert::Infallible;

            const OUTPUT_TYPE: PyStaticExpr = $hint;

            fn into_pyobject(self, py: Python<'py>) -> Result<Self::Output, Self::Error> {
                Ok(self.0.into_bound(py))
            }
        }
    };
}

hinted!(
    /// A dictionary with string keys.
    Dict,
    DICT
);
hinted!(
    /// A list of dictionaries with string keys.
    Dicts,
    LIST_OF_DICT
);
hinted!(
    /// Any callable.
    Function,
    CALLABLE
);
hinted!(
    /// A filesystem path.
    FsPath,
    PATH
);
hinted!(
    /// Any object.
    Any,
    ANY
);
