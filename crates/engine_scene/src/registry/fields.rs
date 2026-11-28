use super::*;

/// Snapshot of one declared, editable top-level field in a game's serialized component.
#[derive(Clone, Debug)]
pub struct InspectedField {
    pub type_name: &'static str,
    pub field: ComponentField,
    pub value: ComponentValue,
}

impl ComponentFieldKind {
    fn accepts(self, v: &ComponentValue) -> bool {
        match self {
            Self::Boolean => v.is_boolean(),
            Self::Integer => v.is_i64() || v.is_u64(),
            Self::Number => v.is_number(),
            Self::Text => v.is_string(),
            Self::Vector3 => v
                .as_array()
                .is_some_and(|a| a.len() == 3 && a.iter().all(ComponentValue::is_number)),
            Self::EntityReference => {
                v.is_null()
                    || v.as_str()
                        .is_some_and(|s| s.parse::<crate::PersistentId>().is_ok())
            }
            Self::AssetReference => {
                v.is_null()
                    || v.as_str()
                        .is_some_and(|s| s.parse::<engine_core::AssetId>().is_ok())
            }
            Self::ReadOnly => false,
        }
    }
}

impl Scene {
    /// Captures editable game fields only when requested. Entity references use persistent IDs.
    pub fn inspect_game_fields(
        &self,
        entity: Entity,
    ) -> Result<Vec<InspectedField>, ComponentError> {
        if !self.contains(entity) {
            return Err(ComponentError::MissingEntity);
        }
        let mut result = Vec::new();
        let mut budget = 0;
        for (&name, reg) in &self.component_registry().registrations {
            if reg.protected || reg.descriptor.inspection.fields.is_empty() {
                continue;
            }
            let (Some(encode), Some(store)) = (&reg.encode, self.runtime_components.erased(reg.id))
            else {
                continue;
            };
            let Some(data) = encode(store, entity)? else {
                continue;
            };
            let data = OwnedJson(Some(data));
            charge(data.get(), name, &mut budget)?;
            for field in &reg.descriptor.inspection.fields {
                if let Some(value) = data.get().get(&field.name)
                    && field.kind.accepts(value)
                {
                    result.push(InspectedField {
                        type_name: name,
                        field: field.clone(),
                        value: value.clone(),
                    });
                }
            }
        }
        Ok(result)
    }

    /// Compare-and-set a declared field through the scene's own codec. Returns the
    /// canonical stored value (e.g. a number rounded to the component's f32).
    pub fn edit_game_field(
        &mut self,
        entity: Entity,
        name: &str,
        field: &str,
        expected: &ComponentValue,
        next: &ComponentValue,
    ) -> Result<ComponentValue, ComponentError> {
        self.edit_game_field_with_assets(entity, name, field, expected, next, |_| false)
    }

    /// Edit a field with a lookup against the current asset registry. Setting a new
    /// nonempty asset ID requires a registered target. Clearing still uses the codec.
    pub fn edit_game_field_with_assets(
        &mut self,
        entity: Entity,
        name: &str,
        field: &str,
        expected: &ComponentValue,
        next: &ComponentValue,
        registered: impl FnOnce(engine_core::AssetId) -> bool,
    ) -> Result<ComponentValue, ComponentError> {
        if !self.contains(entity) {
            return Err(ComponentError::MissingEntity);
        }
        let reg = self
            .component_registry()
            .registrations
            .get(name)
            .ok_or_else(|| ComponentError::UnknownType(name.into()))?;
        let type_name = reg.descriptor.type_name;
        let reject = |s: &str| ComponentError::InvalidValue {
            type_name,
            stage: "field edit",
            reason: s.into(),
        };
        if reg.protected {
            return Err(ComponentError::EngineOwned(type_name));
        }
        let (Some(encode), Some(decode)) = (&reg.encode, &reg.decode) else {
            return Err(ComponentError::RuntimeOnlyType(name.into()));
        };
        let kind = reg
            .descriptor
            .inspection
            .fields
            .iter()
            .find(|f| f.name == field)
            .ok_or_else(|| reject("undeclared field"))?
            .kind;
        if !kind.accepts(next) {
            return Err(reject("field is read-only or its value has the wrong type"));
        }
        charge(next, name, &mut 0)?;
        let store = self
            .runtime_components
            .erased(reg.id)
            .ok_or_else(|| reject("component missing"))?;
        let encoded = encode(store, entity)?.ok_or_else(|| reject("component missing"))?;
        let encoded = OwnedJson(Some(encoded));
        charge(encoded.get(), name, &mut 0)?;
        let mut proposed = encoded.into_inner();
        let slot = proposed
            .get_mut(field)
            .ok_or_else(|| reject("field missing"))?;
        if !kind.accepts(slot) || slot != expected {
            return Err(reject("field changed since inspection"));
        }
        if slot == next {
            return Ok(slot.clone());
        }
        if kind == ComponentFieldKind::EntityReference
            && let Some(id) = next.as_str()
        {
            let id = id
                .parse()
                .map_err(|_| reject("invalid persistent entity ID"))?;
            if self.find_persistent(id).is_none() {
                return Err(reject("referenced entity is not present in this scene"));
            }
        }
        if kind == ComponentFieldKind::AssetReference
            && let Some(value) = next.as_str()
        {
            let id = value.parse().map_err(|_| reject("invalid asset ID"))?;
            if !registered(id) {
                return Err(reject("asset is no longer in the active registry"));
            }
        }
        *slot = next.clone();
        charge(&proposed, name, &mut 0)?;
        let staged = decode(proposed.clone())?;
        let normalized = OwnedJson(Some(staged.encoded()?));
        charge(normalized.get(), name, &mut 0)?;
        let actual = normalized
            .get()
            .get(field)
            .filter(|v| kind.accepts(v))
            .ok_or_else(|| reject("codec did not preserve the edited field"))?;
        if matches!(
            kind,
            ComponentFieldKind::EntityReference | ComponentFieldKind::AssetReference
        ) && actual != next
        {
            return Err(reject("codec changed the selected reference"));
        }
        proposed[field] = actual.clone();
        if &proposed != normalized.get() {
            return Err(reject("codec changed another field"));
        }
        let actual = actual.clone();
        if &actual != expected {
            staged.install(self, entity);
        }
        Ok(actual)
    }
}
