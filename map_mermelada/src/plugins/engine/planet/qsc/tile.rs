/*
|------------------------------------------------------------------------------------------------------------------------|
|----------------------------------------------------|TILE DE LA CARA|---------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

use bevy::{math::U64Vec2, prelude::*};

use super::{
    face::CubeFace,
    height_provider::{TileHeights, request_heights},
    mesh::generate_grid,
    tile_provider::request_tile,
};

/// Una hoja del quadtree de una cara. Al agregarse, `on_add_tile` le genera el mesh.
#[derive(Component, Clone, Debug)]
#[require(Transform, Visibility)]
pub struct Tile {
    pub orientation: CubeFace,
    pub position: U64Vec2,
    pub zoom_level: u8,
    pub resolution: u8,
    pub radio: f32,
}

impl Tile {
    pub fn new(
        orientation: CubeFace,
        position: U64Vec2,
        zoom_level: u8,
        resolution: u8,
        radio: f32,
    ) -> Self {
        Self {
            orientation,
            position,
            zoom_level,
            resolution,
            radio,
        }
    }
}

/*
|------------------------------------------------------------------------------------------------------------------------|
|------------------------------------------------------|MATERIALES|------------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

const BASE_COLOR: Color = Color::srgb(0.6, 0.6, 0.6);

/// Material POR DEFECTO (cuando el planeta no tiene `TileProvider`): uno por nivel de zoom.
/// Se crean a demanda (no depende del orden en que se agreguen los plugins).
#[derive(Resource)]
pub struct TileMaterials {
    /// true = cada nivel del quadtree tiene un color distinto (para ver el LOD). Tecla C.
    pub debug_colors: bool,
    by_depth: Vec<Handle<StandardMaterial>>,
}

impl Default for TileMaterials {
    fn default() -> Self {
        Self {
            debug_colors: true,
            by_depth: Vec::new(),
        }
    }
}

impl TileMaterials {
    fn color_for(&self, depth: u8) -> Color {
        if self.debug_colors {
            // paleta cíclica: niveles vecinos siempre tienen colores bien distintos
            Color::hsl((depth as f32 * 47.0) % 360.0, 0.65, 0.5)
        } else {
            BASE_COLOR
        }
    }

    /// Material para un nivel; lo crea si todavía no existe.
    pub fn get(
        &mut self,
        depth: u8,
        materials: &mut Assets<StandardMaterial>,
    ) -> Handle<StandardMaterial> {
        while self.by_depth.len() <= depth as usize {
            let d = self.by_depth.len() as u8;
            let handle = materials.add(StandardMaterial {
                base_color: self.color_for(d),
                perceptual_roughness: 0.9,
                ..default()
            });
            self.by_depth.push(handle);
        }
        self.by_depth[depth as usize].clone()
    }

    /// Activa/desactiva los colores por nivel y actualiza los materiales existentes.
    pub fn set_debug_colors(&mut self, on: bool, materials: &mut Assets<StandardMaterial>) {
        self.debug_colors = on;
        for (d, handle) in self.by_depth.iter().enumerate() {
            let color = self.color_for(d as u8);
            if let Some(mut mat) = materials.get_mut(handle) {
                mat.base_color = color;
            }
        }
    }
}

/*
|------------------------------------------------------------------------------------------------------------------------|
|-------------------------------------------------------|OBSERVER|-------------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

/// Cada tile nuevo: 1) pide sus ALTURAS al `HeightProvider` del planeta (si tiene),
/// 2) genera su mesh, 3) pide su MATERIAL al `TileProvider` (ver `tile_provider.rs`).
fn on_add_tile(ev: On<Add<Tile>>, mut commands: Commands) {
    let tile_entity = ev.entity;
    // las peticiones necesitan &mut World (corren sistemas del usuario) => comando
    commands.queue(move |world: &mut World| init_tile(world, tile_entity));
}

/// Alturas -> mesh -> material.
pub fn init_tile(world: &mut World, tile_entity: Entity) {
    // si llegaron alturas, `TileHeights` se insertó y su observer ya arma el mesh
    if !request_heights(world, tile_entity) {
        build_tile_mesh(world, tile_entity);
    }
    request_tile(world, tile_entity);
}

/// (Re)genera el mesh de un tile con sus `TileHeights` actuales (o liso si no tiene).
pub fn build_tile_mesh(world: &mut World, tile_entity: Entity) {
    let Ok(entity) = world.get_entity(tile_entity) else {
        return; // el tile se borró mientras tanto
    };
    let Some(tile) = entity.get::<Tile>() else {
        return;
    };
    // vértices relativos al centro del tile => el tile se ubica con su Transform
    let tile_mesh = generate_grid(tile, entity.get::<TileHeights>().map(|h| h.0.as_slice()));
    let handle = world.resource_mut::<Assets<Mesh>>().add(tile_mesh.mesh);
    // el Mesh3d anterior (si había) se suelta y Bevy libera su asset solo
    world.entity_mut(tile_entity).insert((
        Mesh3d(handle),
        Transform::from_translation(tile_mesh.center),
    ));
}

/*
|------------------------------------------------------------------------------------------------------------------------|
|--------------------------------------------------------|PLUGIN|--------------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

pub fn tile_plugin(app: &mut App) {
    app.init_resource::<TileMaterials>()
        .add_observer(on_add_tile);
}
