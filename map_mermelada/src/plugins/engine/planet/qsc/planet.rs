/*
|------------------------------------------------------------------------------------------------------------------------|
|-------------------------------------------------------|PLANETA|--------------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

use bevy::{platform::collections::HashMap, prelude::*};

use super::{
    face::{CubeFace, Face, spawn_face},
    tile::Tile,
    tile_provider::{TilePending, TileRetiring},
};

/// Parámetros del LOD de un planeta (se copian a cada cara al crearla).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LodSettings {
    /// Profundidad máxima del quadtree (nivel de zoom máximo).
    pub max_depth: u8,
    /// Cuántos tiles de cada nivel se mantienen alrededor del objetivo.
    pub detail: u32,
    /// Vértices por lado de cada tile (8 => 7x7 quads).
    pub resolution: u8,
    /// Más alto = se subdivide antes (más detalle a la misma distancia).
    pub quality: f32,
}

impl Default for LodSettings {
    fn default() -> Self {
        Self {
            max_depth: 24,
            detail: 4,
            resolution: 16,
            quality: 4.0,
        }
    }
}

/// Agregar este componente a una entidad es TODO lo que hace falta para tener un planeta.
/// `Transform` y `Visibility` se agregan solos (sin ellos los tiles hijos no se renderizan).
///
/// Planetas grandes (p. ej. la Tierra, `Planet::new(6_378_137.0)`): usar
/// `.with_min_quad_size(1.0)` para que el zoom llegue hasta ~1 m. El origen flotante
/// (`origin.rs`) se encarga de la precisión; no rotes el planeta (rotá el sol).
#[derive(Component, Clone, Debug)]
#[require(Transform, Visibility, PlanetStats)]
pub struct Planet {
    pub radius: f32,
    pub lod: LodSettings,
}

impl Planet {
    pub fn new(radius: f32) -> Self {
        Self {
            radius,
            lod: LodSettings::default(),
        }
    }

    pub fn with_max_depth(mut self, max_depth: u8) -> Self {
        // >30 no tiene sentido con f32 y spatialtree admite hasta 60
        self.lod.max_depth = max_depth.clamp(1, 30);
        self
    }

    pub fn with_detail(mut self, detail: u32) -> Self {
        self.lod.detail = detail;
        self
    }

    pub fn with_resolution(mut self, resolution: u8) -> Self {
        self.lod.resolution = resolution.max(2);
        self
    }

    pub fn with_lod_quality(mut self, quality: f32) -> Self {
        self.lod.quality = quality.max(0.01);
        self
    }

    /// Calcula `max_depth` para que el quad más chico mida aprox. `size` (mismas unidades
    /// que el radio). Llamalo DESPUÉS de `with_resolution`.
    /// Tierra con `size = 1.0` (1 m) => max_depth 21.
    pub fn with_min_quad_size(mut self, size: f32) -> Self {
        let face_arc = self.radius as f64 * std::f64::consts::FRAC_PI_2;
        let quads_per_tile = (self.lod.resolution.max(2) - 1) as f64;
        let depth = (face_arc / (quads_per_tile * size.max(1e-6) as f64))
            .log2()
            .ceil();
        self.lod.max_depth = (depth as i32).clamp(1, 30) as u8;
        self
    }

    /// Tamaño del quad más chico con la configuración actual.
    pub fn min_quad_size(&self) -> f32 {
        let face_arc = self.radius as f64 * std::f64::consts::FRAC_PI_2;
        let quads_per_tile = (self.lod.resolution.max(2) - 1) as f64;
        (face_arc / quads_per_tile / (1u64 << self.lod.max_depth) as f64) as f32
    }
}

/// Estadísticas del planeta, se actualizan solas cada frame (las usa el HUD).
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct PlanetStats {
    /// Cantidad de tiles (hojas del quadtree) en las 6 caras.
    pub tiles: usize,
    /// Nivel de zoom (profundidad) más alto que hay ahora mismo.
    pub max_zoom: u8,
    /// Tiles esperando su material / sus texturas.
    pub loading: usize,
    /// Tiles viejos que siguen visibles hasta que lleguen sus reemplazos.
    pub retiring: usize,
}

/*
|------------------------------------------------------------------------------------------------------------------------|
|-----------------------------------------------------|OBSERVADORES|-----------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

// Cuando se añada un planeta agregamos las caras (￣﹏￣；)
fn on_add_planet(ev: On<Add<Planet>>, planets: Query<&Planet>, mut commands: Commands) {
    let planet_entity = ev.entity;
    let Ok(planet) = planets.get(planet_entity) else {
        return;
    };
    for orientation in CubeFace::ALL {
        spawn_face(planet_entity, orientation, planet, &mut commands);
    }
}

/*
|------------------------------------------------------------------------------------------------------------------------|
|-------------------------------------------------------|SISTEMAS|-------------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

/// Cuenta los tiles de cada planeta (tile -> cara -> planeta).
fn update_planet_stats(
    mut planets: Query<(Entity, &mut PlanetStats)>,
    faces: Query<&Face>,
    tiles: Query<(&Tile, &ChildOf, Has<TilePending>, Has<TileRetiring>)>,
) {
    let mut acc: HashMap<Entity, PlanetStats> = HashMap::default();
    for (tile, child_of, pending, retiring) in &tiles {
        let Ok(face) = faces.get(child_of.parent()) else {
            continue;
        };
        let stats = acc.entry(face.planet).or_default();
        if retiring {
            stats.retiring += 1;
            continue;
        }
        stats.tiles += 1;
        stats.loading += pending as usize;
        stats.max_zoom = stats.max_zoom.max(tile.zoom_level);
    }
    for (entity, mut stats) in &mut planets {
        let new = acc.get(&entity).copied().unwrap_or_default();
        stats.set_if_neq(new);
    }
}

/*
|------------------------------------------------------------------------------------------------------------------------|
|----------------------------------------------------|PLUGIN MANAGER|----------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

pub fn planet_plugin(app: &mut App) {
    app.add_observer(on_add_planet)
        .add_systems(PostUpdate, update_planet_stats);
}
