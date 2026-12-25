//! Registries of subjects and cases, kept in registration order.

use std::rc::Rc;

use futures::future::LocalBoxFuture;
use indexmap::IndexMap;
use serde_json::{Map, Value};

use crate::host::{CaseDefinition, HostError, HostResult, HostValue, Sut, SutDefinition};
use crate::types::{EvaluationCase, SutRegistration, SutRole};

/// A failed registry operation.
#[derive(Debug, Clone, thiserror::Error)]
pub enum RegistryError {
    #[error("SUT already registered: {0}")]
    DuplicateSut(String),
    #[error("SUT not found: {0}")]
    SutNotFound(String),
    #[error("Case already registered: {0}")]
    DuplicateCase(String),
    #[error("Case not found: {0}")]
    CaseNotFound(String),
    /// The subject's factory or the case's loader failed.
    #[error("{0}")]
    Host(#[from] HostError),
}

type Factory<V> = dyn Fn(Option<&Map<String, Value>>) -> HostResult<Box<dyn Sut<V>>>;

/// A definition made of registration metadata and a factory closure.
pub struct FnSutDefinition<V: HostValue> {
    registration: SutRegistration,
    factory: Box<Factory<V>>,
}

impl<V: HostValue> FnSutDefinition<V> {
    /// A definition that instantiates with `factory`.
    pub fn new(
        registration: SutRegistration,
        factory: impl Fn(Option<&Map<String, Value>>) -> HostResult<Box<dyn Sut<V>>> + 'static,
    ) -> Self {
        Self {
            registration,
            factory: Box::new(factory),
        }
    }
}

impl<V: HostValue> SutDefinition<V> for FnSutDefinition<V> {
    fn registration(&self) -> &SutRegistration {
        &self.registration
    }

    fn create(&self, config: Option<&Map<String, Value>>) -> HostResult<Box<dyn Sut<V>>> {
        (self.factory)(config)
    }
}

/// Subject definitions by identifier.
pub struct SutRegistry<V: HostValue> {
    definitions: IndexMap<String, Rc<dyn SutDefinition<V>>>,
}

impl<V: HostValue> Default for SutRegistry<V> {
    fn default() -> Self {
        Self {
            definitions: IndexMap::new(),
        }
    }
}

impl<V: HostValue> SutRegistry<V> {
    /// An empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a definition.
    ///
    /// # Errors
    /// Returns [`RegistryError::DuplicateSut`] when its identifier is taken.
    pub fn register(
        &mut self,
        definition: Rc<dyn SutDefinition<V>>,
    ) -> Result<&mut Self, RegistryError> {
        let id = definition.registration().id.clone();
        if self.definitions.contains_key(&id) {
            return Err(RegistryError::DuplicateSut(id));
        }
        self.definitions.insert(id, definition);
        Ok(self)
    }

    /// The definition with `id`.
    pub fn get(&self, id: &str) -> Option<Rc<dyn SutDefinition<V>>> {
        self.definitions.get(id).cloned()
    }

    /// The definition with `id`.
    ///
    /// # Errors
    /// Returns [`RegistryError::SutNotFound`].
    pub fn get_or_throw(&self, id: &str) -> Result<Rc<dyn SutDefinition<V>>, RegistryError> {
        self.get(id)
            .ok_or_else(|| RegistryError::SutNotFound(id.to_owned()))
    }

    /// Every definition.
    pub fn definitions(&self) -> Vec<Rc<dyn SutDefinition<V>>> {
        self.definitions.values().cloned().collect()
    }

    fn filtered(&self, keep: impl Fn(&SutRegistration) -> bool) -> Vec<Rc<dyn SutDefinition<V>>> {
        self.definitions
            .values()
            .filter(|definition| keep(definition.registration()))
            .cloned()
            .collect()
    }

    /// The definitions with `role`.
    pub fn get_by_role(&self, role: SutRole) -> Vec<Rc<dyn SutDefinition<V>>> {
        self.filtered(|registration| registration.role == role)
    }

    /// The definitions tagged `tag`.
    pub fn get_by_tag(&self, tag: &str) -> Vec<Rc<dyn SutDefinition<V>>> {
        self.filtered(|registration| registration.tags.iter().any(|own| own == tag))
    }

    /// The identifiers.
    pub fn list(&self) -> Vec<String> {
        self.definitions.keys().cloned().collect()
    }

    /// The registration metadata.
    pub fn list_registrations(&self) -> Vec<SutRegistration> {
        self.definitions
            .values()
            .map(|definition| definition.registration().clone())
            .collect()
    }

    /// Whether `id` is registered.
    pub fn has(&self, id: &str) -> bool {
        self.definitions.contains_key(id)
    }

    /// The number of definitions.
    pub fn len(&self) -> usize {
        self.definitions.len()
    }

    /// Whether there are no definitions.
    pub fn is_empty(&self) -> bool {
        self.definitions.is_empty()
    }

    /// Remove every definition.
    pub fn clear(&mut self) {
        self.definitions.clear();
    }

    /// Instantiate the subject with `id`.
    ///
    /// # Errors
    /// Returns [`RegistryError::SutNotFound`], or the factory's error.
    pub fn create(
        &self,
        id: &str,
        config: Option<&Map<String, Value>>,
    ) -> Result<Box<dyn Sut<V>>, RegistryError> {
        Ok(self.get_or_throw(id)?.create(config)?)
    }
}

/// Case definitions by identifier.
pub struct CaseRegistry<V: HostValue> {
    definitions: IndexMap<String, Rc<dyn CaseDefinition<V>>>,
}

impl<V: HostValue> Default for CaseRegistry<V> {
    fn default() -> Self {
        Self {
            definitions: IndexMap::new(),
        }
    }
}

impl<V: HostValue> CaseRegistry<V> {
    /// An empty registry.
    pub fn new() -> Self {
        Self::default()
    }

    /// Add a definition.
    ///
    /// # Errors
    /// Returns [`RegistryError::DuplicateCase`] when its identifier is taken.
    pub fn register(
        &mut self,
        definition: Rc<dyn CaseDefinition<V>>,
    ) -> Result<&mut Self, RegistryError> {
        let id = definition.case().case_id.clone();
        if self.definitions.contains_key(&id) {
            return Err(RegistryError::DuplicateCase(id));
        }
        self.definitions.insert(id, definition);
        Ok(self)
    }

    /// Add definitions in order, stopping at the first duplicate.
    ///
    /// # Errors
    /// Returns [`RegistryError::DuplicateCase`]; definitions before it stay registered.
    pub fn register_all(
        &mut self,
        definitions: impl IntoIterator<Item = Rc<dyn CaseDefinition<V>>>,
    ) -> Result<&mut Self, RegistryError> {
        for definition in definitions {
            self.register(definition)?;
        }
        Ok(self)
    }

    /// The definition with `id`.
    pub fn get(&self, id: &str) -> Option<Rc<dyn CaseDefinition<V>>> {
        self.definitions.get(id).cloned()
    }

    /// The definition with `id`.
    ///
    /// # Errors
    /// Returns [`RegistryError::CaseNotFound`].
    pub fn get_or_throw(&self, id: &str) -> Result<Rc<dyn CaseDefinition<V>>, RegistryError> {
        self.get(id)
            .ok_or_else(|| RegistryError::CaseNotFound(id.to_owned()))
    }

    /// Every definition.
    pub fn definitions(&self) -> Vec<Rc<dyn CaseDefinition<V>>> {
        self.definitions.values().cloned().collect()
    }

    fn filtered(&self, keep: impl Fn(&EvaluationCase) -> bool) -> Vec<Rc<dyn CaseDefinition<V>>> {
        self.definitions
            .values()
            .filter(|definition| keep(definition.case()))
            .cloned()
            .collect()
    }

    /// The definitions of class `case_class`.
    pub fn get_by_class(&self, case_class: &str) -> Vec<Rc<dyn CaseDefinition<V>>> {
        self.filtered(|case| case.case_class.as_deref() == Some(case_class))
    }

    /// The definitions tagged `tag`.
    pub fn get_by_tag(&self, tag: &str) -> Vec<Rc<dyn CaseDefinition<V>>> {
        self.filtered(|case| {
            case.tags
                .as_ref()
                .is_some_and(|tags| tags.iter().any(|own| own == tag))
        })
    }

    /// The identifiers.
    pub fn list(&self) -> Vec<String> {
        self.definitions.keys().cloned().collect()
    }

    /// The case specifications.
    pub fn list_cases(&self) -> Vec<EvaluationCase> {
        self.definitions
            .values()
            .map(|definition| definition.case().clone())
            .collect()
    }

    /// The distinct non-empty classes, in order of first appearance.
    pub fn list_classes(&self) -> Vec<String> {
        let mut classes: Vec<String> = Vec::new();
        for definition in self.definitions.values() {
            if let Some(class) = definition
                .case()
                .case_class
                .as_ref()
                .filter(|class| !class.is_empty())
                && !classes.contains(class)
            {
                classes.push(class.clone());
            }
        }
        classes
    }

    /// Whether `id` is registered.
    pub fn has(&self, id: &str) -> bool {
        self.definitions.contains_key(id)
    }

    /// The number of definitions.
    pub fn len(&self) -> usize {
        self.definitions.len()
    }

    /// Whether there are no definitions.
    pub fn is_empty(&self) -> bool {
        self.definitions.is_empty()
    }

    /// Remove every definition.
    pub fn clear(&mut self) {
        self.definitions.clear();
    }

    /// Load the resource of the case with `id`.
    ///
    /// # Errors
    /// Returns [`RegistryError::CaseNotFound`], or the loader's error.
    pub fn get_input(&self, id: &str) -> LocalBoxFuture<'static, Result<V, RegistryError>> {
        let definition = self.get_or_throw(id);
        Box::pin(async move { Ok(definition?.get_input().await?) })
    }

    /// The algorithm inputs of the case with `id`.
    ///
    /// # Errors
    /// Returns [`RegistryError::CaseNotFound`], or the host function's error.
    pub fn get_inputs(&self, id: &str) -> Result<V, RegistryError> {
        Ok(self.get_or_throw(id)?.get_inputs()?)
    }
}
