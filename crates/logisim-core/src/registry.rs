use crate::component::ComponentFactory;
use crate::splitter::SplitterFactory;
use std::collections::HashMap;
use std::sync::Arc;

/// Registry of all built-in and dynamically loaded `ComponentFactory` implementations.
#[derive(Clone, Debug, Default)]
pub struct FactoryRegistry {
    by_lib_and_name: HashMap<(String, String), Arc<dyn ComponentFactory>>,
    by_name: HashMap<String, Arc<dyn ComponentFactory>>,
    library_order: Vec<String>,
    library_tools: HashMap<String, Vec<String>>,
}

impl FactoryRegistry {
    pub fn new() -> Self {
        let mut reg = Self::default();
        reg.register(SplitterFactory::arc());
        reg
    }

    pub fn register(&mut self, factory: Arc<dyn ComponentFactory>) {
        let lib = factory.library_id().to_string();
        let name = factory.name().to_string();
        if !self.library_order.contains(&lib) {
            self.library_order.push(lib.clone());
        }
        let list = self.library_tools.entry(lib.clone()).or_default();
        if !list.contains(&name) {
            list.push(name.clone());
        }
        self.by_lib_and_name
            .insert((lib, name.clone()), factory.clone());
        self.by_name.entry(name).or_insert(factory);
    }

    pub fn get(&self, library_id: Option<&str>, name: &str) -> Option<Arc<dyn ComponentFactory>> {
        if let Some(lib) = library_id {
            if let Some(f) = self.by_lib_and_name.get(&(lib.to_string(), name.to_string())) {
                return Some(f.clone());
            }
        }
        self.by_name.get(name).cloned()
    }

    pub fn library_ids(&self) -> &[String] {
        &self.library_order
    }

    pub fn tools_in_library(&self, library_id: &str) -> &[String] {
        self.library_tools
            .get(library_id)
            .map(Vec::as_slice)
            .unwrap_or(&[])
    }

    pub fn all_factories(&self) -> impl Iterator<Item = &Arc<dyn ComponentFactory>> {
        self.by_lib_and_name.values()
    }
}
