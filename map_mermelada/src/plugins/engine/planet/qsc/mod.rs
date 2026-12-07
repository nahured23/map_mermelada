/*
|------------------------------------------------------------------------------------------------------------------------|
|-------------------------------------------|Quadrilateralized Spherical Cube|-------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

//! Plugin independiente de planetas con LOD por quadtree.
//!
//! Uso mínimo (con `DefaultPlugins` ya agregado):
//! ```ignore
//! app.add_plugins(qsc_plugin);
//! commands.spawn(Planet::new(50.0));
//! ```
//! Eso solo ya:
//! * crea las 6 caras con sus quadtrees y los 4 tiles base de cada una,
//! * si no hay cámara 3D, crea una `PlanetCamera` (rueda = zoom, arrastrar = orbitar),
//! * si no hay luz direccional, crea una,
//! * muestra un HUD con el nivel de zoom (LOD) y la cantidad de tiles,
//! * a medida que te acercás, subdivide los tiles (y al alejarte los vuelve a unir).
//!
//! Para darle textura a los tiles: `TileProvider` (ver `tile_provider.rs`).
//! Para darle relieve (mapa de altura por vértice): `HeightProvider` (ver `height_provider.rs`).
//! Planetas grandes: el origen flotante (`origin.rs`) mantiene la cámara cerca de (0,0,0).
//!
//! Todos los módulos usan rutas relativas (`super::`), así que la carpeta `qsc`
//! se puede mover a cualquier lugar del proyecto sin tocar nada.

// Es una API pública: no todo se usa desde dentro del proyecto.
#![allow(dead_code)]

pub mod face;
pub mod height_provider;
pub mod lod;
pub mod mesh;
pub mod origin;
pub mod planet;
pub mod tile;
pub mod tile_provider;
pub mod viewer;

#[cfg(test)]
mod tests;

use bevy::prelude::*;

use face::face_plugin;
use height_provider::height_provider_plugin;
use lod::lod_plugin;
use origin::origin_plugin;
use planet::planet_plugin;
use tile::tile_plugin;
use tile_provider::tile_provider_plugin;
use viewer::viewer_plugin;

/// Todo lo que normalmente se necesita desde afuera.
#[allow(unused_imports)]
pub mod prelude {
    pub use super::face::{CubeFace, Face, FaceLodTarget, FaceTilesChanged, LodPoint, TileChange};
    pub use super::height_provider::{HeightProvider, PlanetTerrain, TileHeights};
    pub use super::lod::{LodViewer, QscDebug};
    pub use super::origin::{FloatingOrigin, FloatingOriginOffset, FloatingOriginSettings};
    pub use super::planet::{LodSettings, Planet, PlanetStats};
    pub use super::qsc_plugin;
    pub use super::tile::{Tile, TileMaterials};
    pub use super::tile_provider::{
        TileHold, TileProvider, TileRequest, TileResponse, TileStreamingSettings,
    };
    pub use super::viewer::{PlanetCamera, PlanetViewerSettings};
}

pub fn qsc_plugin(app: &mut App) {
    app.add_plugins(planet_plugin)
        .add_plugins(face_plugin)
        .add_plugins(tile_plugin)
        .add_plugins(tile_provider_plugin)
        .add_plugins(height_provider_plugin)
        .add_plugins(lod_plugin)
        .add_plugins(viewer_plugin)
        .add_plugins(origin_plugin);
}
