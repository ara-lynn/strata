//! Cheap immutable checkpoints; writes copy only values still held by a snapshot.
use std::{
    collections::{HashMap, hash_map},
    hash::Hash,
    ops::Index,
    sync::Arc,
};
#[derive(Clone, Debug, PartialEq)]
pub struct SharedMap<K: Eq + Hash, V> {
    values: HashMap<K, Arc<V>>,
}
impl<K: Eq + Hash, V> Default for SharedMap<K, V> {
    fn default() -> Self {
        Self {
            values: HashMap::new(),
        }
    }
}
impl<K: Eq + Hash, V: Clone> SharedMap<K, V> {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn len(&self) -> usize {
        self.values.len()
    }
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }
    pub fn clear(&mut self) {
        self.values.clear();
    }
    pub fn contains_key(&self, k: &K) -> bool {
        self.values.contains_key(k)
    }
    pub fn shared(&self, k: &K) -> Option<Arc<V>> {
        self.values.get(k).cloned()
    }
    pub fn is_current(&self, k: &K, v: &Arc<V>) -> bool {
        self.values
            .get(k)
            .is_some_and(|current| Arc::ptr_eq(current, v))
    }
    pub fn get(&self, k: &K) -> Option<&V> {
        self.values.get(k).map(Arc::as_ref)
    }
    pub fn get_mut(&mut self, k: &K) -> Option<&mut V> {
        self.values.get_mut(k).map(Arc::make_mut)
    }
    pub fn insert(&mut self, k: K, v: V) -> Option<V> {
        self.values
            .insert(k, Arc::new(v))
            .map(|v| Arc::try_unwrap(v).unwrap_or_else(|v| (*v).clone()))
    }
    pub fn remove(&mut self, k: &K) -> Option<V> {
        self.values
            .remove(k)
            .map(|v| Arc::try_unwrap(v).unwrap_or_else(|v| (*v).clone()))
    }
    pub fn iter(&self) -> impl Iterator<Item = (&K, &V)> {
        self.values.iter().map(|(k, v)| (k, v.as_ref()))
    }
    pub fn values(&self) -> impl Iterator<Item = &V> {
        self.values.values().map(Arc::as_ref)
    }
    pub fn values_mut(&mut self) -> impl Iterator<Item = &mut V> {
        self.values.values_mut().map(Arc::make_mut)
    }
    pub fn retain(&mut self, mut f: impl FnMut(&K, &V) -> bool) {
        self.values.retain(|k, v| f(k, v.as_ref()));
    }
    pub fn entry(&mut self, k: K) -> Entry<'_, K, V> {
        Entry(self.values.entry(k))
    }
}
pub struct Entry<'a, K, V>(hash_map::Entry<'a, K, Arc<V>>);
impl<'a, K: Eq + Hash, V: Clone> Entry<'a, K, V> {
    pub fn or_insert(self, v: V) -> &'a mut V {
        Arc::make_mut(self.0.or_insert_with(|| Arc::new(v)))
    }
    pub fn or_insert_with(self, f: impl FnOnce() -> V) -> &'a mut V {
        Arc::make_mut(self.0.or_insert_with(|| Arc::new(f())))
    }
    pub fn or_default(self) -> &'a mut V
    where
        V: Default,
    {
        self.or_insert_with(V::default)
    }
}
impl<K: Eq + Hash, V: Clone> Index<&K> for SharedMap<K, V> {
    type Output = V;
    fn index(&self, k: &K) -> &V {
        self.get(k).expect("missing map key")
    }
}
impl<'a, K: Eq + Hash, V: Clone> IntoIterator for &'a SharedMap<K, V> {
    type Item = (&'a K, &'a V);
    type IntoIter =
        std::iter::Map<hash_map::Iter<'a, K, Arc<V>>, fn((&'a K, &'a Arc<V>)) -> (&'a K, &'a V)>;
    fn into_iter(self) -> Self::IntoIter {
        self.values.iter().map(|(k, v)| (k, v.as_ref()))
    }
}
