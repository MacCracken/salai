//! Scene editing — entity CRUD, component editing, undo/redo, and scene serialization.
//!
//! All mutations are recorded in the undo/redo history via [`muharrir::History`].
//! Every recorded action carries the state before and after the change, and
//! [`undo`] / [`redo`] replay it on the world.
//!
//! Undoing a deletion spawns a new entity, because kiran never reuses an
//! [`Entity`] handle. Actions therefore refer to entities by a
//! stable id that follows the entity through delete/undo cycles.

use std::collections::{HashMap, HashSet};
use std::fs::Metadata;
use std::io::{self, ErrorKind, Write as _};
use std::path::Path;

use anyhow::{Context as _, bail, ensure};
use kiran::scene::{
    Children, EntityDef, LightComponent, Material, Name, Parent, PhysicsDef, Position, PrefabDef,
    SceneDefinition, SoundDef, Tags,
};
use kiran::{Entity, World};
use muharrir::history::{Action, History};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::editor::EditorApp;

/// Available component types for the "Add Component" dropdown.
pub const COMPONENT_TYPES: &[&str] = &["Position", "Light", "Tags", "Material"];

/// Every component type an entity snapshot has to carry.
const SNAPSHOT_TYPES: [&str; 5] = ["Name", "Position", "Light", "Tags", "Material"];

/// Scene-level data that is not part of any entity (a world resource).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SceneInfo {
    /// Display name of the scene.
    pub name: String,
    /// Scene description.
    pub description: String,
    /// Entity templates defined in the scene.
    pub prefabs: Vec<PrefabDef>,
}

/// Scene-file fields that kiran does not keep on the entity it spawns.
///
/// Attached as a component on load so that saving writes them back.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct SceneSource {
    /// Prefab the entity is an instance of.
    pub prefab: Option<String>,
    /// Sound source definition.
    pub sound: Option<SoundDef>,
    /// Physics body definition.
    pub physics: Option<PhysicsDef>,
}

// ---------------------------------------------------------------------------
// Stable ids
// ---------------------------------------------------------------------------

/// Id under which history actions refer to an entity that was respawned.
struct StableId(u64);

/// Where respawned entities live now: stable id -> current handle.
#[derive(Default)]
struct RespawnedEntities(HashMap<u64, Entity>);

fn stable_id(world: &World, entity: Entity) -> u64 {
    world
        .get_component::<StableId>(entity)
        .map_or(entity.id(), |id| id.0)
}

fn resolve_entity(world: &World, id: u64) -> anyhow::Result<Entity> {
    let entity = world
        .get_resource::<RespawnedEntities>()
        .and_then(|map| map.0.get(&id).copied())
        .unwrap_or_else(|| Entity::from_id(id));
    ensure!(world.is_alive(entity), "entity {entity} no longer exists");
    Ok(entity)
}

/// Spawn an entity that takes over the history of `id`.
fn spawn_as(world: &mut World, id: u64) -> anyhow::Result<Entity> {
    let entity = world.spawn();
    world.insert_component(entity, StableId(id))?;
    if let Some(map) = world.get_resource_mut::<RespawnedEntities>() {
        map.0.insert(id, entity);
    } else {
        world.insert_resource(RespawnedEntities(HashMap::from([(id, entity)])));
    }
    Ok(entity)
}

// ---------------------------------------------------------------------------
// Components as JSON values
// ---------------------------------------------------------------------------

/// Read a component as a history value; `Null` if the entity does not have it.
fn read_component(world: &World, entity: Entity, component_type: &str) -> Value {
    match component_type {
        "Name" => world.get_component::<Name>(entity).map(|n| json!(n.0)),
        "Position" => world
            .get_component::<Position>(entity)
            .map(|p| json!(p.0.to_array())),
        "Light" => world
            .get_component::<LightComponent>(entity)
            .map(|l| json!(l.intensity)),
        "Tags" => world.get_component::<Tags>(entity).map(|t| json!(t.0)),
        "Material" => world.get_component::<Material>(entity).map(|m| json!(m)),
        _ => None,
    }
    .unwrap_or(Value::Null)
}

/// Write a component from a history value; `Null` removes it.
fn write_component(
    world: &mut World,
    entity: Entity,
    component_type: &str,
    value: &Value,
) -> anyhow::Result<()> {
    if value.is_null() {
        match component_type {
            "Name" => drop(world.remove_component::<Name>(entity)),
            "Position" => drop(world.remove_component::<Position>(entity)),
            "Light" => drop(world.remove_component::<LightComponent>(entity)),
            "Tags" => drop(world.remove_component::<Tags>(entity)),
            "Material" => drop(world.remove_component::<Material>(entity)),
            _ => bail!("unknown component type {component_type}"),
        }
        return Ok(());
    }
    match component_type {
        "Name" => world.insert_component(entity, Name(String::deserialize(value)?))?,
        "Position" => {
            let position = <[f32; 3]>::deserialize(value)?;
            world.insert_component(entity, Position(position.into()))?;
        }
        "Light" => {
            let intensity = f32::deserialize(value)?;
            world.insert_component(entity, LightComponent { intensity })?;
        }
        "Tags" => world.insert_component(entity, Tags(Vec::deserialize(value)?))?,
        "Material" => world.insert_component(entity, Material::deserialize(value)?)?,
        _ => bail!("unknown component type {component_type}"),
    }
    Ok(())
}

/// Set a component and record the values before and after.
fn change_component(
    world: &mut World,
    entity: Entity,
    kind: &'static str,
    component_type: &str,
    after: Value,
    history: &mut History,
) -> anyhow::Result<()> {
    ensure!(world.is_alive(entity), "entity {entity} no longer exists");
    let before = read_component(world, entity, component_type);
    write_component(world, entity, component_type, &after)?;
    history.record(
        "inspector",
        Action::new(
            kind,
            json!({
                "entity": stable_id(world, entity),
                "component": component_type,
                "before": before,
                "after": after,
            }),
        ),
    );
    Ok(())
}

// ---------------------------------------------------------------------------
// Edits
// ---------------------------------------------------------------------------

/// Add an entity at the origin of the world and record the action in history.
pub fn add_entity(
    world: &mut World,
    tracked: &mut Vec<Entity>,
    history: &mut History,
    name: &str,
) -> anyhow::Result<Entity> {
    let entity = world.spawn();
    world.insert_component(entity, Name(name.to_string()))?;
    // Scene files give every entity a position, and without one it could not be
    // seen or picked in the viewport until the scene is reloaded.
    world.insert_component(entity, Position(hisab::Vec3::ZERO))?;
    tracked.push(entity);

    history.record(
        "scene",
        Action::new("add_entity", json!({ "entity": entity.id(), "name": name })),
    );
    tracing::info!(entity = %entity, name, "entity added");
    Ok(entity)
}

/// Delete entities together with their children, as a single undoable action.
///
/// Dead handles, duplicates, and entities whose ancestor is also being deleted
/// are skipped. Returns the number of entities removed, children included.
/// Fails, deleting nothing, if one of them is its own ancestor.
pub fn delete_entities(
    editor: &mut EditorApp,
    entities: &[Entity],
    history: &mut History,
) -> anyhow::Result<usize> {
    let world = &editor.world;
    let requested: HashSet<Entity> = entities.iter().copied().collect();
    let mut doomed = Vec::new();
    // Checked for all of them first, so that a failure deletes nothing.
    for &entity in entities.iter().filter(|&&e| world.is_alive(e)) {
        if !ancestors(world, entity)?
            .iter()
            .any(|e| requested.contains(e))
        {
            doomed.push(entity);
        }
    }

    let count_before = editor.world.entity_count();
    let mut deleted = Vec::new();
    for entity in doomed {
        if !editor.world.is_alive(entity) {
            continue; // listed twice
        }
        let record = DeletedEntity::capture(editor, entity);
        editor.despawn_entity(entity)?;
        deleted.push(record);
    }
    let removed = count_before - editor.world.entity_count();
    if !deleted.is_empty() {
        history.record(
            "scene",
            Action::new("delete_entities", json!({ "deleted": deleted })),
        );
        tracing::info!(removed, "entities deleted");
    }
    Ok(removed)
}

/// Set the position of an entity and record the change.
///
/// Fails for a dead entity or a position that is not finite.
pub fn set_position(
    world: &mut World,
    entity: Entity,
    position: hisab::Vec3,
    history: &mut History,
) -> anyhow::Result<()> {
    ensure!(position.is_finite(), "position must be finite");
    change_component(
        world,
        entity,
        "set_position",
        "Position",
        json!(position.to_array()),
        history,
    )
}

/// Set the name of an entity and record the change.
pub fn set_name(
    world: &mut World,
    entity: Entity,
    new_name: &str,
    history: &mut History,
) -> anyhow::Result<()> {
    change_component(world, entity, "set_name", "Name", json!(new_name), history)
}

/// Set the light intensity of an entity and record the change.
///
/// Fails for a dead entity or an intensity that is not finite.
pub fn set_light_intensity(
    world: &mut World,
    entity: Entity,
    intensity: f32,
    history: &mut History,
) -> anyhow::Result<()> {
    ensure!(intensity.is_finite(), "light intensity must be finite");
    change_component(
        world,
        entity,
        "set_light_intensity",
        "Light",
        json!(intensity),
        history,
    )
}

/// Whether an entity has a component, by type name.
#[must_use]
pub fn has_component(world: &World, entity: Entity, component_type: &str) -> bool {
    world.is_alive(entity) && !read_component(world, entity, component_type).is_null()
}

/// Add a component with default values to an entity by type name. Records in history.
///
/// Does nothing if the entity already has the component: its values are kept.
pub fn add_component(
    world: &mut World,
    entity: Entity,
    component_type: &str,
    history: &mut History,
) -> anyhow::Result<()> {
    let default = match component_type {
        "Position" => json!([0.0, 0.0, 0.0]),
        "Light" => json!(1.0),
        "Tags" => json!([]),
        "Material" => json!(Material::default()),
        _ => {
            tracing::warn!(component_type, "unknown component type");
            return Ok(());
        }
    };
    if has_component(world, entity, component_type) {
        tracing::warn!(entity = %entity, component_type, "component already present");
        return Ok(());
    }
    change_component(
        world,
        entity,
        "add_component",
        component_type,
        default,
        history,
    )?;
    tracing::info!(entity = %entity, component_type, "component added");
    Ok(())
}

/// Remove a component from an entity by type name. Records in history.
pub fn remove_component(
    world: &mut World,
    entity: Entity,
    component_type: &str,
    history: &mut History,
) {
    if !COMPONENT_TYPES.contains(&component_type) {
        tracing::warn!(component_type, "unknown component type");
        return;
    }
    if !has_component(world, entity, component_type) {
        return;
    }
    match change_component(
        world,
        entity,
        "remove_component",
        component_type,
        Value::Null,
        history,
    ) {
        Ok(()) => tracing::info!(entity = %entity, component_type, "component removed"),
        Err(e) => tracing::error!(error = %e, component_type, "failed to remove component"),
    }
}

/// Add a prefab to the scene and record the action.
///
/// A prefab with the same name is replaced.
pub fn add_prefab(world: &mut World, prefab: PrefabDef, history: &mut History) {
    let name = prefab.name.clone();
    let after = json!(prefab);
    let before = replace_prefab(world, &name, Some(prefab));
    history.record(
        "scene",
        Action::new(
            "add_prefab",
            json!({ "name": name, "before": before, "after": after }),
        ),
    );
    tracing::info!(name, "prefab added to scene");
}

/// Set or remove the prefab called `name`, returning the previous definition.
fn replace_prefab(world: &mut World, name: &str, prefab: Option<PrefabDef>) -> Option<PrefabDef> {
    if world.get_resource::<SceneInfo>().is_none() {
        world.insert_resource(SceneInfo::default());
    }
    let prefabs = &mut world.get_resource_mut::<SceneInfo>()?.prefabs;
    let existing = prefabs.iter().position(|p| p.name == name);
    match (existing, prefab) {
        (Some(i), Some(new)) => Some(std::mem::replace(&mut prefabs[i], new)),
        (Some(i), None) => Some(prefabs.remove(i)),
        (None, Some(new)) => {
            prefabs.push(new);
            None
        }
        (None, None) => None,
    }
}

// ---------------------------------------------------------------------------
// Undo / redo
// ---------------------------------------------------------------------------

/// An entity and its children, captured so that a deletion can be undone.
#[derive(Debug, Serialize, Deserialize)]
struct EntitySnapshot {
    id: u64,
    components: serde_json::Map<String, Value>,
    #[serde(with = "source_toml")]
    source: SceneSource,
    children: Vec<EntitySnapshot>,
}

/// Stores a [`SceneSource`] as TOML inside the JSON of a history entry: sounds and
/// colliders may contain infinite numbers, which JSON cannot express.
mod source_toml {
    use super::SceneSource;
    use serde::{Deserialize as _, Deserializer, Serializer, de, ser};

    pub fn serialize<S: Serializer>(source: &SceneSource, out: S) -> Result<S::Ok, S::Error> {
        out.serialize_str(&toml::to_string(source).map_err(ser::Error::custom)?)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(input: D) -> Result<SceneSource, D::Error> {
        toml::from_str(&String::deserialize(input)?).map_err(de::Error::custom)
    }
}

impl EntitySnapshot {
    fn capture(world: &World, entity: Entity) -> Self {
        Self {
            id: stable_id(world, entity),
            components: SNAPSHOT_TYPES
                .iter()
                .map(|&ty| (ty.to_string(), read_component(world, entity, ty)))
                .filter(|(_, value)| !value.is_null())
                .collect(),
            source: world
                .get_component::<SceneSource>(entity)
                .cloned()
                .unwrap_or_default(),
            children: live_children(world, entity)
                .map(|child| Self::capture(world, child))
                .collect(),
        }
    }

    fn respawn(&self, world: &mut World, parent: Option<Entity>) -> anyhow::Result<Entity> {
        let entity = spawn_as(world, self.id)?;
        for (component_type, value) in &self.components {
            write_component(world, entity, component_type, value)?;
        }
        if self.source != SceneSource::default() {
            world.insert_component(entity, self.source.clone())?;
        }
        if let Some(parent) = parent {
            kiran::scene::set_parent(world, entity, parent)?;
        }
        for child in &self.children {
            child.respawn(world, Some(entity))?;
        }
        Ok(entity)
    }
}

/// A deleted entity and the place in the hierarchy it was removed from.
#[derive(Debug, Serialize, Deserialize)]
struct DeletedEntity {
    parent: Option<u64>,
    /// Index among the parent's children, or among the scene's root entities.
    index: usize,
    entity: EntitySnapshot,
}

impl DeletedEntity {
    fn capture(editor: &EditorApp, entity: Entity) -> Self {
        let world = &editor.world;
        let parent = world.get_component::<Parent>(entity).map(|p| p.0);
        let siblings = match parent {
            Some(parent) => world
                .get_component::<Children>(parent)
                .map_or(&[][..], |c| &c.0),
            None => &editor.tracked_entities,
        };
        Self {
            parent: parent.map(|p| stable_id(world, p)),
            index: siblings
                .iter()
                .position(|&e| e == entity)
                .unwrap_or(siblings.len()),
            entity: EntitySnapshot::capture(world, entity),
        }
    }

    fn restore(&self, editor: &mut EditorApp) -> anyhow::Result<()> {
        let parent = self
            .parent
            .map(|id| resolve_entity(&editor.world, id))
            .transpose()?;
        let entity = self.entity.respawn(&mut editor.world, parent)?;
        let siblings = match parent {
            Some(parent) => {
                let Some(children) = editor.world.get_component_mut::<Children>(parent) else {
                    return Ok(());
                };
                children.0.retain(|&e| e != entity);
                &mut children.0
            }
            None => &mut editor.tracked_entities,
        };
        siblings.insert(self.index.min(siblings.len()), entity);
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Direction {
    Undo,
    Redo,
}

/// Undo the last action: moves the history cursor and reverts the change.
///
/// Returns the kind of the undone action, or `None` if there is nothing to undo.
/// If the change cannot be reverted (say, its entity was despawned behind the
/// editor's back) the action is skipped, so that earlier ones stay reachable.
pub fn undo(editor: &mut EditorApp, history: &mut History) -> anyhow::Result<Option<String>> {
    let Some(entry) = history.undo() else {
        return Ok(None);
    };
    replay(editor, entry.action(), entry.details(), Direction::Undo)
        .with_context(|| format!("cannot undo {}", entry.action()))?;
    Ok(Some(entry.action().to_string()))
}

/// Redo the last undone action: moves the history cursor and reapplies the change.
///
/// Returns the kind of the action, or `None` if there is nothing to redo.
pub fn redo(editor: &mut EditorApp, history: &mut History) -> anyhow::Result<Option<String>> {
    let Some(entry) = history.redo() else {
        return Ok(None);
    };
    replay(editor, entry.action(), entry.details(), Direction::Redo)
        .with_context(|| format!("cannot redo {}", entry.action()))?;
    Ok(Some(entry.action().to_string()))
}

fn replay(
    editor: &mut EditorApp,
    kind: &str,
    details: &Value,
    direction: Direction,
) -> anyhow::Result<()> {
    let entity_id = || details["entity"].as_u64().context("action has no entity");
    let target_value = match direction {
        Direction::Undo => &details["before"],
        Direction::Redo => &details["after"],
    };
    match kind {
        "add_entity" => match direction {
            Direction::Undo => {
                let entity = resolve_entity(&editor.world, entity_id()?)?;
                editor.despawn_entity(entity)?;
            }
            Direction::Redo => {
                let entity = spawn_as(&mut editor.world, entity_id()?)?;
                write_component(&mut editor.world, entity, "Name", &details["name"])?;
                editor
                    .world
                    .insert_component(entity, Position(hisab::Vec3::ZERO))?;
                editor.tracked_entities.push(entity);
            }
        },
        "delete_entities" => {
            let deleted = Vec::<DeletedEntity>::deserialize(&details["deleted"])?;
            match direction {
                // Reverse order, so that every recorded index is valid again.
                Direction::Undo => {
                    for record in deleted.iter().rev() {
                        record.restore(editor)?;
                    }
                }
                Direction::Redo => {
                    for record in &deleted {
                        let entity = resolve_entity(&editor.world, record.entity.id)?;
                        editor.despawn_entity(entity)?;
                    }
                }
            }
        }
        "add_prefab" => {
            let name = details["name"].as_str().context("action has no name")?;
            let prefab = Option::<PrefabDef>::deserialize(target_value)?;
            replace_prefab(&mut editor.world, name, prefab);
        }
        "set_position"
        | "set_name"
        | "set_light_intensity"
        | "add_component"
        | "remove_component" => {
            let component_type = details["component"]
                .as_str()
                .context("action has no component")?;
            let entity = resolve_entity(&editor.world, entity_id()?)?;
            write_component(&mut editor.world, entity, component_type, target_value)?;
        }
        _ => bail!("unknown action"),
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Hierarchy helpers
// ---------------------------------------------------------------------------

pub(crate) fn live_children(world: &World, entity: Entity) -> impl Iterator<Item = Entity> + '_ {
    world
        .get_component::<Children>(entity)
        .into_iter()
        .flat_map(|children| children.0.iter().copied())
        .filter(|&child| world.is_alive(child))
}

/// An entity and all of its descendants, parents first.
pub(crate) fn subtree(world: &World, root: Entity) -> Vec<Entity> {
    let mut seen = HashSet::from([root]);
    let mut entities = vec![root];
    let mut next = 0;
    while let Some(&entity) = entities.get(next) {
        entities.extend(live_children(world, entity).filter(|&child| seen.insert(child)));
        next += 1;
    }
    entities
}

/// The parent, grandparent and so on of an entity, nearest first.
///
/// Fails if the entity is its own ancestor, which kiran does not prevent.
fn ancestors(world: &World, entity: Entity) -> anyhow::Result<Vec<Entity>> {
    let mut ancestors = Vec::new();
    let mut current = entity;
    while let Some(&Parent(parent)) = world.get_component::<Parent>(current)
        && world.is_alive(parent)
    {
        ensure!(
            parent != entity && !ancestors.contains(&parent),
            "entity {entity} is part of a parent cycle"
        );
        ancestors.push(parent);
        current = parent;
    }
    Ok(ancestors)
}

// ---------------------------------------------------------------------------
// Scene files
// ---------------------------------------------------------------------------

/// Extract a prefab definition from an entity.
///
/// Empty for an entity that no longer exists.
#[must_use]
pub fn extract_prefab(world: &World, entity: Entity, prefab_name: &str) -> PrefabDef {
    let name = prefab_name.to_string();
    // kiran would return the components of the entity that took its place.
    if !world.is_alive(entity) {
        return PrefabDef {
            name,
            position: [0.0; 3],
            light_intensity: None,
            tags: Vec::new(),
            material: None,
        };
    }
    let def = extract_entity(world, entity);
    PrefabDef {
        name,
        position: def.position,
        light_intensity: def.light_intensity,
        tags: def.tags,
        material: def.material,
    }
}

/// Spawn a scene, keeping the scene-file data that kiran drops.
///
/// Stores the scene's [`SceneInfo`] as a world resource and attaches a
/// [`SceneSource`] to every entity that needs one. Returns the root entities.
pub fn spawn_scene(world: &mut World, scene: &SceneDefinition) -> anyhow::Result<Vec<Entity>> {
    let roots = kiran::scene::spawn_scene(world, scene)?;
    for (def, &entity) in scene.entities.iter().zip(&roots) {
        attach_source(world, def, entity)?;
    }
    world.insert_resource(SceneInfo {
        name: scene.name.clone(),
        description: scene.description.clone(),
        prefabs: scene.prefabs.clone(),
    });
    Ok(roots)
}

fn attach_source(world: &mut World, def: &EntityDef, entity: Entity) -> anyhow::Result<()> {
    let source = SceneSource {
        prefab: def.prefab.clone(),
        sound: def.sound.clone(),
        physics: def.physics.clone(),
    };
    if source != SceneSource::default() {
        world.insert_component(entity, source)?;
    }
    // kiran spawns children in definition order.
    let children: Vec<Entity> = live_children(world, entity).collect();
    for (child_def, child) in def.children.iter().zip(children) {
        attach_source(world, child_def, child)?;
    }
    Ok(())
}

/// Extract the current scene state from the world into a serializable SceneDefinition.
///
/// The description and prefabs come from the world's [`SceneInfo`].
#[must_use]
pub fn extract_scene(world: &World, entities: &[Entity], scene_name: &str) -> SceneDefinition {
    let info = world.get_resource::<SceneInfo>();
    let prefabs = info.map_or(&[][..], |i| &i.prefabs);
    let entity_defs: Vec<EntityDef> = entities
        .iter()
        .filter(|&&e| world.is_alive(e) && !world.has_component::<Parent>(e))
        .map(|&e| extract_tree(world, e, prefabs))
        .collect();

    SceneDefinition {
        name: scene_name.to_string(),
        description: info.map(|i| i.description.clone()).unwrap_or_default(),
        prefabs: prefabs.to_vec(),
        entities: entity_defs,
    }
}

/// Extract a single entity (and its children) into an EntityDef.
fn extract_tree(world: &World, entity: Entity, prefabs: &[PrefabDef]) -> EntityDef {
    let mut def = extract_entity(world, entity);
    if let Some(source) = world.get_component::<SceneSource>(entity) {
        def.sound = source.sound.clone();
        def.physics = source.physics.clone();
        def.prefab = source.prefab.clone();
        if let Some(name) = &source.prefab
            && let Some(prefab) = prefabs.iter().find(|p| p.name == *name)
            && !inherit_from_prefab(&mut def, prefab)
        {
            tracing::warn!(entity = %def.name, prefab = %name, "entity no longer matches its prefab, saving it without the link");
            def.prefab = None;
        }
    }
    def.children = live_children(world, entity)
        .map(|child| extract_tree(world, child, prefabs))
        .collect();
    def
}

/// Drop the values that `def` inherits from `prefab`, so later changes to the
/// prefab still reach it.
///
/// Returns `false`, leaving `def` alone, if the scene format cannot express the
/// difference: an instance can override prefab values but not remove them.
fn inherit_from_prefab(def: &mut EntityDef, prefab: &PrefabDef) -> bool {
    const ORIGIN: [f32; 3] = [0.0; 3];
    let removed_something = (def.position == ORIGIN && prefab.position != ORIGIN)
        || (def.light_intensity.is_none() && prefab.light_intensity.is_some())
        || (def.material.is_none() && prefab.material.is_some())
        || prefab.tags.iter().any(|tag| !def.tags.contains(tag));
    if removed_something {
        return false;
    }
    if def.position == prefab.position {
        def.position = ORIGIN;
    }
    if def.light_intensity == prefab.light_intensity {
        def.light_intensity = None;
    }
    if def.material == prefab.material {
        def.material = None;
    }
    def.tags.retain(|tag| !prefab.tags.contains(tag));
    true
}

/// Extract an entity's own components, without children or scene-file data.
fn extract_entity(world: &World, entity: Entity) -> EntityDef {
    EntityDef {
        name: world
            .get_component::<Name>(entity)
            .map(|n| n.0.clone())
            .unwrap_or_else(|| format!("Entity {entity}")),
        position: world
            .get_component::<Position>(entity)
            .map_or([0.0; 3], |p| p.0.to_array()),
        light_intensity: world
            .get_component::<LightComponent>(entity)
            .map(|l| l.intensity),
        tags: world
            .get_component::<Tags>(entity)
            .map(|t| t.0.clone())
            .unwrap_or_default(),
        material: world.get_component::<Material>(entity).cloned(),
        children: Vec::new(),
        prefab: None,
        sound: None,
        physics: None,
    }
}

/// Serialize a scene to TOML string.
pub fn scene_to_toml(scene: &SceneDefinition) -> Result<String, toml::ser::Error> {
    toml::to_string_pretty(scene)
}

/// Save a scene to a file.
///
/// An existing file is replaced only once the new content is completely written,
/// so a failed save leaves the previous version intact. Where that is not possible
/// (say, in a write-protected directory) the file is written in place.
///
/// Fails without touching the file if kiran could not load the result again, say
/// because it is too large.
pub fn save_scene(scene: &SceneDefinition, path: &str) -> anyhow::Result<()> {
    let toml_str = scene_to_toml(scene)?;
    kiran::scene::load_scene(&toml_str).context("the saved scene could not be loaded again")?;
    write_file(Path::new(path), toml_str.as_bytes())
        .with_context(|| format!("cannot write {path}"))?;
    tracing::info!(path, entities = scene.entities.len(), "scene saved");
    Ok(())
}

/// Write a file so that a failure leaves the previous version intact, if possible.
fn write_file(path: &Path, contents: &[u8]) -> io::Result<()> {
    // Follow symlinks: renaming over one would replace the link, not its target.
    let target = match std::fs::canonicalize(path) {
        Ok(target) => target,
        // A new file (or a link to one): there is no previous version to protect.
        Err(e) if e.kind() == ErrorKind::NotFound => return std::fs::write(path, contents),
        Err(e) => return Err(e),
    };
    let existing = std::fs::metadata(&target)?;
    if !existing.is_file() {
        return Err(io::Error::other("not a regular file"));
    }
    // Replacing a file takes no permission to write to it, so check for that first.
    std::fs::OpenOptions::new().write(true).open(&target)?;

    match replace_file(&target, &existing, contents) {
        // This place does not allow replacing the file. Other errors, like a full
        // disk, would destroy the previous version when writing it in place.
        Err(e)
            if matches!(
                e.kind(),
                ErrorKind::PermissionDenied
                    | ErrorKind::ReadOnlyFilesystem
                    | ErrorKind::ResourceBusy
                    | ErrorKind::AlreadyExists
                    | ErrorKind::Unsupported
            ) =>
        {
            tracing::warn!(path = %target.display(), error = %e, "cannot replace file, writing in place");
            std::fs::write(&target, contents)
        }
        result => result,
    }
}

/// Write to a temporary file next to `target`, then rename it into place.
fn replace_file(target: &Path, existing: &Metadata, contents: &[u8]) -> io::Result<()> {
    // Not derived from the file's name, which may already be as long as possible.
    let temp = target.with_file_name(format!(".salai-{}.tmp", std::process::id()));

    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)?;
    let result = (|| {
        // The new file may have one as well, inherited from its directory.
        if has_acl(target) || has_acl(&temp) {
            return Err(ErrorKind::Unsupported.into());
        }
        keep_ownership(&file, existing)?;
        file.set_permissions(existing.permissions())?;
        file.write_all(contents)?;
        file.sync_all()?;
        std::fs::rename(&temp, target)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result
}

/// Give a replacement the owner and group of the file it replaces.
///
/// Fails if that is not possible, or if the file has other names (hard links)
/// that would keep the old content.
#[cfg(unix)]
fn keep_ownership(file: &std::fs::File, existing: &Metadata) -> io::Result<()> {
    use std::os::unix::fs::{MetadataExt as _, fchown};
    if existing.nlink() > 1 {
        return Err(ErrorKind::Unsupported.into());
    }
    let created = file.metadata()?;
    if (created.uid(), created.gid()) != (existing.uid(), existing.gid()) {
        fchown(file, Some(existing.uid()), Some(existing.gid()))?;
    }
    Ok(())
}

#[cfg(not(unix))]
fn keep_ownership(_file: &std::fs::File, _existing: &Metadata) -> io::Result<()> {
    Ok(())
}

/// Whether a file has an access control list, or that cannot be told.
///
/// A replacement would not get the list. Worse, the group permissions of such a
/// file are the upper limit of its list, not what the group may do.
#[cfg(target_os = "linux")]
fn has_acl(path: &Path) -> bool {
    use rustix::io::Errno;
    !matches!(
        rustix::fs::getxattr_query(path, "system.posix_acl_access"),
        Err(Errno::NODATA | Errno::NOTSUP)
    )
}

#[cfg(not(target_os = "linux"))]
fn has_acl(_path: &Path) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_entity_records_history() {
        let mut world = World::new();
        let mut tracked = Vec::new();
        let mut history = History::new();

        let e = add_entity(&mut world, &mut tracked, &mut history, "Player").unwrap();
        assert!(world.is_alive(e));
        assert_eq!(tracked.len(), 1);
        assert_eq!(history.len(), 1);

        let name = world.get_component::<Name>(e).unwrap();
        assert_eq!(name.0, "Player");
    }

    #[test]
    fn set_position_records_before_after() {
        let mut world = World::new();
        let mut history = History::new();
        let e = world.spawn();
        world
            .insert_component(e, Position(hisab::Vec3::ZERO))
            .unwrap();

        set_position(&mut world, e, hisab::Vec3::new(1.0, 2.0, 3.0), &mut history).unwrap();

        let pos = world.get_component::<Position>(e).unwrap();
        assert_eq!(pos.0.x, 1.0);
        assert_eq!(pos.0.y, 2.0);
        assert_eq!(pos.0.z, 3.0);

        assert_eq!(history.len(), 1);
        let entry = &history.entries()[0];
        assert_eq!(entry.action(), "set_position");
    }

    #[test]
    fn set_name_records_change() {
        let mut world = World::new();
        let mut history = History::new();
        let e = world.spawn();
        world.insert_component(e, Name("Old".into())).unwrap();

        set_name(&mut world, e, "New", &mut history).unwrap();

        let name = world.get_component::<Name>(e).unwrap();
        assert_eq!(name.0, "New");
        assert_eq!(history.len(), 1);
    }

    #[test]
    fn set_light_intensity_records_change() {
        let mut world = World::new();
        let mut history = History::new();
        let e = world.spawn();

        set_light_intensity(&mut world, e, 0.8, &mut history).unwrap();

        let light = world.get_component::<LightComponent>(e).unwrap();
        assert_eq!(light.intensity, 0.8);
        assert_eq!(history.len(), 1);
    }

    #[test]
    fn extract_scene_basic() {
        let mut world = World::new();
        let e = world.spawn();
        world.insert_component(e, Name("Hero".into())).unwrap();
        world
            .insert_component(e, Position(hisab::Vec3::new(1.0, 0.0, 0.0)))
            .unwrap();
        world
            .insert_component(e, Tags(vec!["player".into()]))
            .unwrap();

        let scene = extract_scene(&world, &[e], "TestScene");
        assert_eq!(scene.name, "TestScene");
        assert_eq!(scene.entities.len(), 1);
        assert_eq!(scene.entities[0].name, "Hero");
        assert_eq!(scene.entities[0].position, [1.0, 0.0, 0.0]);
        assert_eq!(scene.entities[0].tags, vec!["player"]);
    }

    #[test]
    fn extract_scene_with_children() {
        let mut world = World::new();
        let parent = world.spawn();
        let child = world.spawn();
        world
            .insert_component(parent, Name("Parent".into()))
            .unwrap();
        world.insert_component(child, Name("Child".into())).unwrap();
        kiran::scene::set_parent(&mut world, child, parent).unwrap();

        let scene = extract_scene(&world, &[parent, child], "Hierarchy");
        assert_eq!(scene.entities.len(), 1); // only root
        assert_eq!(scene.entities[0].children.len(), 1);
        assert_eq!(scene.entities[0].children[0].name, "Child");
    }

    #[test]
    fn scene_to_toml_roundtrip() {
        let mut world = World::new();
        let e = world.spawn();
        world.insert_component(e, Name("Test".into())).unwrap();
        world
            .insert_component(e, Position(hisab::Vec3::new(1.0, 2.0, 3.0)))
            .unwrap();

        let scene = extract_scene(&world, &[e], "RoundTrip");
        let toml_str = scene_to_toml(&scene).unwrap();

        // Parse back
        let loaded = kiran::scene::load_scene(&toml_str).unwrap();
        assert_eq!(loaded.name, "RoundTrip");
        assert_eq!(loaded.entities.len(), 1);
        assert_eq!(loaded.entities[0].name, "Test");
    }

    #[test]
    fn extract_scene_skips_dead() {
        let mut world = World::new();
        let alive = world.spawn();
        let dead = world.spawn();
        world.insert_component(alive, Name("Alive".into())).unwrap();
        world.insert_component(dead, Name("Dead".into())).unwrap();
        world.despawn(dead).unwrap();

        let scene = extract_scene(&world, &[alive, dead], "FilterDead");
        assert_eq!(scene.entities.len(), 1);
        assert_eq!(scene.entities[0].name, "Alive");
    }

    #[test]
    fn multiple_edits_undo_sequence() {
        let mut world = World::new();
        let mut tracked = Vec::new();
        let mut history = History::new();

        let e = add_entity(&mut world, &mut tracked, &mut history, "A").unwrap();
        set_position(&mut world, e, hisab::Vec3::new(5.0, 0.0, 0.0), &mut history).unwrap();
        set_name(&mut world, e, "B", &mut history).unwrap();

        assert_eq!(history.len(), 3);

        // Undo all
        let entry = history.undo().unwrap();
        assert_eq!(entry.action(), "set_name");

        let entry = history.undo().unwrap();
        assert_eq!(entry.action(), "set_position");

        let entry = history.undo().unwrap();
        assert_eq!(entry.action(), "add_entity");

        assert!(!history.can_undo());

        // Redo all
        history.redo();
        history.redo();
        history.redo();
        assert!(!history.can_redo());
    }

    #[test]
    fn add_component_position() {
        let mut world = World::new();
        let mut history = History::new();
        let e = world.spawn();

        add_component(&mut world, e, "Position", &mut history).unwrap();
        assert!(world.get_component::<Position>(e).is_some());
        assert_eq!(history.len(), 1);
    }

    #[test]
    fn add_component_all_types() {
        let mut world = World::new();
        let mut history = History::new();
        let e = world.spawn();

        for &comp_type in COMPONENT_TYPES {
            add_component(&mut world, e, comp_type, &mut history).unwrap();
        }
        assert_eq!(history.len(), 4);
        assert!(world.get_component::<Position>(e).is_some());
        assert!(world.get_component::<LightComponent>(e).is_some());
        assert!(world.get_component::<Tags>(e).is_some());
        assert!(world.get_component::<Material>(e).is_some());
    }

    #[test]
    fn remove_component_position() {
        let mut world = World::new();
        let mut history = History::new();
        let e = world.spawn();
        world
            .insert_component(e, Position(hisab::Vec3::ZERO))
            .unwrap();

        remove_component(&mut world, e, "Position", &mut history);
        assert!(world.get_component::<Position>(e).is_none());
        assert_eq!(history.len(), 1);
    }

    #[test]
    fn remove_component_not_present() {
        let mut world = World::new();
        let mut history = History::new();
        let e = world.spawn();

        remove_component(&mut world, e, "Light", &mut history);
        assert_eq!(history.len(), 0); // no action recorded
    }

    #[test]
    fn add_component_unknown_type() {
        let mut world = World::new();
        let mut history = History::new();
        let e = world.spawn();

        add_component(&mut world, e, "FakeComponent", &mut history).unwrap();
        assert_eq!(history.len(), 0); // not recorded
    }

    #[test]
    fn extract_prefab_basic() {
        let mut world = World::new();
        let e = world.spawn();
        world.insert_component(e, Name("Hero".into())).unwrap();
        world
            .insert_component(e, Position(hisab::Vec3::new(1.0, 2.0, 3.0)))
            .unwrap();
        world
            .insert_component(e, Tags(vec!["player".into()]))
            .unwrap();

        let prefab = extract_prefab(&world, e, "HeroPrefab");
        assert_eq!(prefab.name, "HeroPrefab");
        assert_eq!(prefab.position, [1.0, 2.0, 3.0]);
        assert_eq!(prefab.tags, vec!["player"]);
    }

    // -- undo / redo -------------------------------------------------------

    fn scene(app: &EditorApp) -> SceneDefinition {
        extract_scene(&app.world, &app.tracked_entities, "S")
    }

    fn add(app: &mut EditorApp, history: &mut History, name: &str) -> Entity {
        add_entity(&mut app.world, &mut app.tracked_entities, history, name).unwrap()
    }

    /// Undo everything, then redo everything, checking the scene at every step
    /// against `states`, the scene after 0, 1, 2, ... actions.
    fn check_replay(app: &mut EditorApp, history: &mut History, states: &[SceneDefinition]) {
        assert_eq!(history.cursor(), states.len() - 1);
        for expected in states.iter().rev().skip(1) {
            assert!(undo(app, history).unwrap().is_some());
            assert_eq!(&scene(app), expected);
        }
        assert_eq!(undo(app, history).unwrap(), None);
        for expected in &states[1..] {
            assert!(redo(app, history).unwrap().is_some());
            assert_eq!(&scene(app), expected);
        }
        assert_eq!(redo(app, history).unwrap(), None);
    }

    #[test]
    fn every_edit_can_be_undone_and_redone() {
        let mut app = EditorApp::new();
        let mut history = History::new();
        let mut states = vec![scene(&app)];

        let e = add(&mut app, &mut history, "A");
        states.push(scene(&app));
        set_position(
            &mut app.world,
            e,
            hisab::Vec3::new(0.1, -2.5, 1e20),
            &mut history,
        )
        .unwrap();
        states.push(scene(&app));
        set_name(&mut app.world, e, "B \"quoted\" \u{1F980}", &mut history).unwrap();
        states.push(scene(&app));
        set_light_intensity(&mut app.world, e, 0.3, &mut history).unwrap();
        states.push(scene(&app));
        set_light_intensity(&mut app.world, e, 0.7, &mut history).unwrap();
        states.push(scene(&app));
        add_component(&mut app.world, e, "Material", &mut history).unwrap();
        states.push(scene(&app));
        remove_component(&mut app.world, e, "Light", &mut history);
        states.push(scene(&app));
        let prefab = extract_prefab(&app.world, e, "P");
        add_prefab(&mut app.world, prefab, &mut history);
        states.push(scene(&app));
        assert_eq!(delete_entities(&mut app, &[e], &mut history).unwrap(), 1);
        states.push(scene(&app));

        // Twice, because the second pass works on respawned entities.
        check_replay(&mut app, &mut history, &states);
        check_replay(&mut app, &mut history, &states);
        assert!(history.verify());
    }

    #[test]
    fn undoing_the_first_position_removes_the_component() {
        let mut app = EditorApp::new();
        let mut history = History::new();
        let e = app.spawn_entity();
        set_position(&mut app.world, e, hisab::Vec3::ONE, &mut history).unwrap();

        undo(&mut app, &mut history).unwrap();
        assert!(!has_component(&app.world, e, "Position"));
    }

    #[test]
    fn deleting_a_subtree_restores_order_parent_and_selection_safely() {
        let mut app = EditorApp::new();
        let mut history = History::new();
        let a = add(&mut app, &mut history, "A");
        let b = add(&mut app, &mut history, "B");
        let c = add(&mut app, &mut history, "C");
        for (i, parent) in [(0, b), (1, b), (2, b)] {
            let child = app.world.spawn();
            app.world
                .insert_component(child, Name(format!("child {i}")))
                .unwrap();
            app.world
                .insert_component(
                    child,
                    SceneSource {
                        prefab: None,
                        sound: Some(SoundDef {
                            source: format!("{i}.ogg"),
                            volume: 0.5,
                            spatial: true,
                            looping: false,
                        }),
                        physics: None,
                    },
                )
                .unwrap();
            kiran::scene::set_parent(&mut app.world, child, parent).unwrap();
        }
        let full = scene(&app);
        let middle = app.world.get_component::<Children>(b).unwrap().0[1];

        // The middle child on its own, then two roots at once. `middle` is
        // listed again: it is dead by then and has to be ignored.
        assert_eq!(
            delete_entities(&mut app, &[middle], &mut history).unwrap(),
            1
        );
        let without_middle = scene(&app);
        assert_eq!(
            delete_entities(&mut app, &[a, b, middle, a], &mut history).unwrap(),
            4
        );
        assert_eq!(app.tracked_entities, [c]);

        undo(&mut app, &mut history).unwrap();
        assert_eq!(scene(&app), without_middle);
        undo(&mut app, &mut history).unwrap();
        assert_eq!(scene(&app), full);
        redo(&mut app, &mut history).unwrap();
        redo(&mut app, &mut history).unwrap();
        assert_eq!(app.tracked_entities, [c]);
    }

    #[test]
    fn deleting_parent_and_child_together_restores_both_once() {
        let mut app = EditorApp::new();
        let mut history = History::new();
        let parent = add(&mut app, &mut history, "P");
        let child = app.world.spawn();
        app.world.insert_component(child, Name("C".into())).unwrap();
        kiran::scene::set_parent(&mut app.world, child, parent).unwrap();
        let before = scene(&app);

        assert_eq!(
            delete_entities(&mut app, &[child, parent], &mut history).unwrap(),
            2
        );
        undo(&mut app, &mut history).unwrap();
        assert_eq!(scene(&app), before);
        assert_eq!(app.entity_count(), 2);
    }

    #[test]
    fn edits_after_an_undone_delete_survive_undo_and_redo() {
        let mut app = EditorApp::new();
        let mut history = History::new();
        let e = add(&mut app, &mut history, "A");
        delete_entities(&mut app, &[e], &mut history).unwrap();
        undo(&mut app, &mut history).unwrap();

        // The entity has a new handle now, and this action is recorded with it.
        let respawned = app.tracked_entities[0];
        assert_ne!(respawned, e);
        set_name(&mut app.world, respawned, "Renamed", &mut history).unwrap();
        let after = scene(&app);

        undo(&mut app, &mut history).unwrap();
        undo(&mut app, &mut history).unwrap();
        assert_eq!(app.entity_count(), 0);
        redo(&mut app, &mut history).unwrap();
        redo(&mut app, &mut history).unwrap();
        assert_eq!(scene(&app), after);
    }

    #[test]
    fn an_action_that_cannot_be_undone_does_not_block_earlier_ones() {
        let mut app = EditorApp::new();
        let mut history = History::new();
        let kept = add(&mut app, &mut history, "Kept");
        let gone = add(&mut app, &mut history, "Gone");
        app.despawn_entity(gone).unwrap(); // behind the history's back

        assert!(undo(&mut app, &mut history).is_err());
        assert_eq!(
            undo(&mut app, &mut history).unwrap().as_deref(),
            Some("add_entity")
        );
        assert!(!app.world.is_alive(kept));
    }

    #[test]
    fn replacing_a_prefab_can_be_undone() {
        let mut app = EditorApp::new();
        let mut history = History::new();
        let e = add(&mut app, &mut history, "A");
        let first = extract_prefab(&app.world, e, "P");
        add_prefab(&mut app.world, first.clone(), &mut history);
        set_light_intensity(&mut app.world, e, 3.0, &mut history).unwrap();
        let second = extract_prefab(&app.world, e, "P");
        add_prefab(&mut app.world, second.clone(), &mut history);

        assert_eq!(scene(&app).prefabs, [second]);
        undo(&mut app, &mut history).unwrap();
        assert_eq!(scene(&app).prefabs, [first]);
    }

    // -- prefab instances --------------------------------------------------

    /// Load, change the first entity, save, reload: the change must survive.
    fn reload_after(change: impl FnOnce(&mut World, Entity)) -> (EntityDef, World, Entity) {
        let source = r#"
name = "S"
[[prefabs]]
name = "P"
position = [1.0, 2.0, 3.0]
light_intensity = 2.0
tags = ["t"]
[[entities]]
name = "E"
prefab = "P"
"#;
        let mut world = World::new();
        let roots = spawn_scene(&mut world, &kiran::scene::load_scene(source).unwrap()).unwrap();
        change(&mut world, roots[0]);
        let saved = scene_to_toml(&extract_scene(&world, &roots, "S")).unwrap();
        let saved = kiran::scene::load_scene(&saved).unwrap();
        let mut world = World::new();
        let roots = spawn_scene(&mut world, &saved).unwrap();
        (saved.entities[0].clone(), world, roots[0])
    }

    #[test]
    fn untouched_prefab_instance_stays_linked() {
        let (def, _, _) = reload_after(|_, _| {});
        assert_eq!(def.prefab.as_deref(), Some("P"));
        assert_eq!(def.position, [0.0; 3]);
        assert_eq!(def.light_intensity, None);
        assert!(def.tags.is_empty());
    }

    #[test]
    fn prefab_instance_moved_to_the_origin_stays_there() {
        let (_, world, e) = reload_after(|world, e| {
            world
                .insert_component(e, Position(hisab::Vec3::ZERO))
                .unwrap();
        });
        assert_eq!(
            world.get_component::<Position>(e).unwrap().0,
            hisab::Vec3::ZERO
        );
        assert_eq!(
            world.get_component::<LightComponent>(e).unwrap().intensity,
            2.0
        );
    }

    #[test]
    fn component_removed_from_prefab_instance_does_not_come_back() {
        let (_, world, e) = reload_after(|world, e| {
            world.remove_component::<LightComponent>(e);
        });
        assert!(!world.has_component::<LightComponent>(e));
        assert_eq!(world.get_component::<Tags>(e).unwrap().0, ["t"]);
    }

    #[test]
    fn overridden_prefab_value_is_saved() {
        let (def, world, e) = reload_after(|world, e| {
            world
                .insert_component(e, LightComponent { intensity: 5.0 })
                .unwrap();
        });
        assert_eq!(def.prefab.as_deref(), Some("P"));
        assert_eq!(
            world.get_component::<LightComponent>(e).unwrap().intensity,
            5.0
        );
    }

    #[test]
    fn component_types_list() {
        assert_eq!(COMPONENT_TYPES.len(), 4);
    }

    #[test]
    fn deleting_keeps_infinite_numbers_for_undo() {
        let toml = r#"
            name = "S"
            [[entities]]
            name = "Ground"
            sound = { source = "wind.ogg", volume = inf }
            [entities.physics]
            body_type = "static"
            collider = { shape = "box", half_extents = [inf, 0.5, inf] }
        "#;
        let mut app = EditorApp::new();
        let mut history = History::new();
        let scene = kiran::scene::load_scene(toml).unwrap();
        app.tracked_entities = spawn_scene(&mut app.world, &scene).unwrap();
        let ground = app.tracked_entities[0];

        delete_entities(&mut app, &[ground], &mut history).unwrap();
        undo(&mut app, &mut history).unwrap();
        let restored = extract_scene(&app.world, &app.tracked_entities, "S");
        assert_eq!(restored, scene);
    }

    #[test]
    fn deleting_part_of_a_parent_cycle_fails_cleanly() {
        let mut app = EditorApp::new();
        let mut history = History::new();
        let [a, b, c] = std::array::from_fn(|_| app.spawn_entity());
        kiran::scene::set_parent(&mut app.world, a, b).unwrap();
        kiran::scene::set_parent(&mut app.world, b, a).unwrap();
        assert!(delete_entities(&mut app, &[c, a], &mut history).is_err());
        assert_eq!(app.entity_count(), 3);
        assert!(history.is_empty());
    }

    #[cfg(unix)]
    mod files {
        use super::*;
        use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _, symlink};
        use std::path::PathBuf;

        fn temp_dir(name: &str) -> PathBuf {
            let dir = std::env::temp_dir().join(format!("salai-{}-{name}", std::process::id()));
            std::fs::create_dir_all(&dir).unwrap();
            dir
        }

        fn chmod(path: &Path, mode: u32) {
            std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode)).unwrap();
        }

        #[test]
        fn replacing_keeps_the_mode_and_leaves_no_temporary_file() {
            let dir = temp_dir("replace");
            let file = dir.join("a.toml");
            std::fs::write(&file, "old").unwrap();
            chmod(&file, 0o640);
            let inode = std::fs::metadata(&file).unwrap().ino();

            write_file(&file, b"new").unwrap();
            let meta = std::fs::metadata(&file).unwrap();
            assert_eq!(std::fs::read(&file).unwrap(), b"new");
            assert_eq!(meta.permissions().mode() & 0o777, 0o640);
            assert_ne!(meta.ino(), inode, "replaced, not overwritten");
            assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
            std::fs::remove_dir_all(&dir).unwrap();
        }

        #[test]
        fn names_of_any_length_can_be_saved_again() {
            let dir = temp_dir("long-name");
            let file = dir.join("n".repeat(255));
            for contents in ["first", "second", "third"] {
                write_file(&file, contents.as_bytes()).unwrap();
                assert_eq!(std::fs::read(&file).unwrap(), contents.as_bytes());
            }
            assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
            std::fs::remove_dir_all(&dir).unwrap();
        }

        #[test]
        #[cfg(target_os = "linux")]
        fn access_control_lists_are_kept() {
            const ACL: &str = "system.posix_acl_access";
            let dir = temp_dir("acl");
            let file = dir.join("a.toml");
            std::fs::write(&file, "old").unwrap();
            // Version 2, then tag, permissions and id: the owner and user 65534 may
            // read and write, the group and everybody else may not.
            let mut acl = 2u32.to_le_bytes().to_vec();
            for (tag, permissions, id) in [
                (0x01u16, 6u16, u32::MAX),
                (0x02, 6, 65534),
                (0x04, 0, u32::MAX),
                (0x10, 6, u32::MAX),
                (0x20, 0, u32::MAX),
            ] {
                acl.extend(tag.to_le_bytes());
                acl.extend(permissions.to_le_bytes());
                acl.extend(id.to_le_bytes());
            }
            let flags = rustix::fs::XattrFlags::empty();
            if rustix::fs::setxattr(&file, ACL, &acl, flags).is_ok() {
                write_file(&file, b"new").unwrap();
                assert_eq!(std::fs::read(&file).unwrap(), b"new");
                let mut kept = vec![0; acl.len() + 1];
                let len = rustix::fs::getxattr(&file, ACL, &mut kept[..]).unwrap();
                assert_eq!(kept[..len], acl);
                assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
            } // else the file system does not support them
            std::fs::remove_dir_all(&dir).unwrap();
        }

        #[test]
        fn hard_links_keep_sharing_their_content() {
            let dir = temp_dir("hard-link");
            let (a, b) = (dir.join("a.toml"), dir.join("b.toml"));
            std::fs::write(&a, "old").unwrap();
            std::fs::hard_link(&a, &b).unwrap();
            write_file(&a, b"new").unwrap();
            assert_eq!(std::fs::read(&b).unwrap(), b"new");
            assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
            std::fs::remove_dir_all(&dir).unwrap();
        }

        #[test]
        fn dangling_links_create_their_target() {
            let dir = temp_dir("dangling");
            let (link, target) = (dir.join("link.toml"), dir.join("target.toml"));
            symlink(&target, &link).unwrap();
            write_file(&link, b"new").unwrap();
            assert_eq!(std::fs::read(&target).unwrap(), b"new");
            assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
            std::fs::remove_dir_all(&dir).unwrap();
        }

        #[test]
        fn protected_places() {
            let dir = temp_dir("protected");
            let file = dir.join("a.toml");
            std::fs::write(&file, "old").unwrap();
            chmod(&dir, 0o555);
            if std::fs::write(dir.join("probe"), "").is_ok() {
                chmod(&dir, 0o755);
                std::fs::remove_dir_all(&dir).unwrap();
                return; // running as root, which ignores permissions
            }
            // The directory does not allow replacing the file, but it can be written.
            write_file(&file, b"new").unwrap();
            assert_eq!(std::fs::read(&file).unwrap(), b"new");

            // The file cannot be written, although it could be replaced.
            chmod(&dir, 0o755);
            chmod(&file, 0o444);
            let error = write_file(&file, b"newer").unwrap_err();
            assert_eq!(error.kind(), ErrorKind::PermissionDenied);
            assert_eq!(std::fs::read(&file).unwrap(), b"new");
            assert!(write_file(&dir, b"x").is_err());
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }
}
