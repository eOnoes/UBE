//! Safe borrowed joins, driven by the smallest dense component set.
use crate::component::SparseSet;
use crate::{Component, ComponentError, Entity, Scene};
use std::any::TypeId;

/// Actual work, independent of elapsed time or machine speed.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct QueryStats {
    pub candidates: usize,
    pub probes: usize,
    pub matched: usize,
}

macro_rules! joins {
    ($read:ident, $write:ident; $($type:ident:$store:ident:$index:ident),+) => {
        impl Scene {
            /// Borrows matching in-memory values without cloning components.
            pub fn $read<$($type: Component),+>(&self, mut visit: impl FnMut(Entity, $(&$type),+)) -> QueryStats {
                $(let Some($store) = self.runtime_components.store::<$type>() else { return QueryStats::default(); };)+
                let driver = [$($store.entities.as_slice()),+].into_iter().min_by_key(|entities| entities.len()).unwrap();
                let mut stats = QueryStats::default();
                for &entity in driver {
                    stats.candidates += 1;
                    stats.probes += [$(stringify!($type)),+].len();
                    let ($(Some($store),)+) = ($($store.get(entity),)+) else { continue; };
                    stats.matched += 1;
                    visit(entity, $($store),+);
                }
                stats
            }

            /// Visits distinct mutable types. References cannot escape the
            /// callback or overlap the next visit; no unsafe code is used.
            pub fn $write<$($type: Component),+>(&mut self, mut visit: impl FnMut(Entity, $(&mut $type),+)) -> Result<QueryStats, ComponentError> {
                let types = [$(TypeId::of::<$type>()),+];
                for (index, value) in types.iter().enumerate() {
                    if types[..index].contains(value) { return Err(ComponentError::RepeatedMutableType); }
                }
                $(self.ensure_component_writable::<$type>()?;)+
                $(let Some($index) = self.runtime_components.index::<$type>() else { return Ok(QueryStats::default()); };)+
                let [$($store),+] = self.runtime_components.stores.get_disjoint_mut([$($index),+])
                    .expect("distinct registered types own distinct storage");
                $(let $store = $store.as_any_mut().downcast_mut::<SparseSet<$type>>().expect("matching typed storage");)+
                let lengths = [$($store.entities.len()),+];
                let (driver, length) = lengths.into_iter().enumerate().min_by_key(|(_, length)| *length).unwrap();
                let mut stats = QueryStats::default();
                for cursor in 0..length {
                    let entity = [$(&$store.entities),+][driver][cursor];
                    stats.candidates += 1;
                    stats.probes += types.len();
                    let ($(Some($store),)+) = ($($store.get_mut(entity),)+) else { continue; };
                    stats.matched += 1;
                    visit(entity, $($store),+);
                }
                Ok(stats)
            }
        }
    };
}
joins!(runtime_for_each, runtime_for_each_mut; A:a:ai);
joins!(runtime_for_each2, runtime_for_each2_mut; A:a:ai, B:b:bi);
joins!(runtime_for_each3, runtime_for_each3_mut; A:a:ai, B:b:bi, C:c:ci);
joins!(runtime_for_each4, runtime_for_each4_mut; A:a:ai, B:b:bi, C:c:ci, D:d:di);
joins!(for_each_component, for_each_component_mut; A:a:ai);
joins!(for_each_component2, for_each_component2_mut; A:a:ai, B:b:bi);
joins!(for_each_component3, for_each_component3_mut; A:a:ai, B:b:bi, C:c:ci);
joins!(for_each_component4, for_each_component4_mut; A:a:ai, B:b:bi, C:c:ci, D:d:di);
