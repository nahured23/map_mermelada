/*
|------------------------------------------------------------------------------------------------------------------------|
|--------------------------------------------------|PROVEEDOR DE ALTURAS|------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

//! La segunda "entrada de llamadas" de los tiles: el MAPA DE ALTURA.
//!
//! Igual que `TileProvider`, pero tu función devuelve un array de flotantes con UNA altura
//! por vértice de la grilla del tile. Al generarse el tile, cada vértice se mueve sobre su
//! dirección radial: `posición = dirección * (radio + altura)`.
//!
//! ```ignore
//! fn mis_alturas(In(req): In<TileRequest>) -> Vec<f32> {
//!     // req.vertex_count() == req.resolution² (8 x 8 = 64 por defecto)
//!     (0..req.vertex_count())
//!         .map(|i| {
//!             let dir = req.vertex_dir(i);         // dirección f64 del vértice i
//!             (dir.x * 10.0).sin() as f32 * 2.0    // altura en metros (unidades del radio)
//!         })
//!         .collect()
//! }
//!
//! commands.spawn((
//!     Planet::new(50.0),
//!     TileProvider::new(mis_tiles),      // material (opcional)
//!     HeightProvider::new(mis_alturas),  // alturas (opcional)
//! ));
//! ```
//!
//! EL ARRAY
//! * Largo: `req.vertex_count()` = `resolution * resolution`.
//! * Orden fila por fila: `i = pv * resolution + pu` (pu sobre el eje u, pv sobre v),
//!   o sea `alturas[i]` va en el vértice con uv `req.vertex_uv(i)` (el mismo UV_0 del mesh).
//!   Si cargás una imagen de alturas del tile: el píxel (px, py) de una imagen de
//!   `resolution x resolution` es el índice `py * resolution + px`.
//! * Unidades: las del radio (metros en la Tierra). 0 = sobre la esfera,
//!   positivo = hacia afuera, negativo = hacia adentro.
//! * OPCIONAL: `(resolution + 2)²` valores = la grilla con 1 vértice extra de borde por lado
//!   (`req.vertex_dir_with_border(i)`). El borde no se dibuja: solo se usa para calcular las
//!   normales => la iluminación no muestra costuras entre tiles.
//! * Un largo distinto => aviso (`warn!`) y el tile queda liso.
//!
//! QUÉ PODÉS DEVOLVER: `Vec<f32>`, `Option<Vec<f32>>` (`None` = tile liso) o `TileHeights`.
//!
//! ASÍNCRONO (p. ej. leer un archivo en otro hilo): devolvé `None`, poné `TileHold` en
//! `req.tile` y cuando tengas los datos insertá `TileHeights(alturas)` en el tile y sacá el
//! `TileHold`. Insertar `TileHeights` en cualquier momento regenera el mesh.
//!
//! Para consultar la altura del terreno desde tus sistemas (poner objetos en el suelo,
//! colisión de la cámara...) usá el `SystemParam` `PlanetTerrain`.

use bevy::{
    ecs::system::{SystemId, SystemParam},
    math::{DVec2, DVec3},
    prelude::*,
};

use super::{
    face::Face,
    mesh::{face_of_dir, height_layout, sphere_to_face_uv_d},
    tile::{Tile, build_tile_mesh},
    tile_provider::{TileRequest, build_request},
};

/*
|------------------------------------------------------------------------------------------------------------------------|
|-----------------------------------------------------|COMPONENTES|------------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

/// Alturas aplicadas a un tile (una por vértice). Las pone el `HeightProvider`, pero
/// también podés insertarlas vos: cada vez que se inserta, el mesh del tile se regenera.
/// (Modificarlas con `get_mut` NO regenera el mesh: volvé a insertarlas.)
#[derive(Component, Clone, Debug, Default, PartialEq)]
pub struct TileHeights(pub Vec<f32>);

/// La función de alturas de un planeta. Ponelo en la MISMA entidad que `Planet`.
#[derive(Component)]
pub struct HeightProvider {
    inner: Option<HeightSystem>,
}

impl HeightProvider {
    /// `system`: cualquier sistema `fn(In<TileRequest>, ...) -> Vec<f32> | Option<Vec<f32>> | TileHeights`.
    pub fn new<R, S, Marker>(system: S) -> Self
    where
        R: IntoTileHeights,
        S: IntoSystem<In<TileRequest>, R, Marker>,
    {
        let system = IntoSystem::into_system(system.map(R::into_tile_heights));
        Self {
            inner: Some(HeightSystem {
                system: Some(Box::new(system)),
                id: None,
            }),
        }
    }
}

/// Tipos que una función de alturas puede devolver.
pub trait IntoTileHeights: Send + Sync + 'static {
    fn into_tile_heights(self) -> Option<Vec<f32>>;
}

impl IntoTileHeights for Vec<f32> {
    fn into_tile_heights(self) -> Option<Vec<f32>> {
        Some(self)
    }
}

impl IntoTileHeights for Option<Vec<f32>> {
    fn into_tile_heights(self) -> Option<Vec<f32>> {
        self
    }
}

impl IntoTileHeights for TileHeights {
    fn into_tile_heights(self) -> Option<Vec<f32>> {
        Some(self.0)
    }
}

/*
|------------------------------------------------------------------------------------------------------------------------|
|---------------------------------------------------|PROVEEDOR (interno)|------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

type HeightOut = Option<Vec<f32>>;

struct HeightSystem {
    /// Sistema sin registrar (se registra la primera vez que se usa).
    system: Option<Box<dyn System<In = In<TileRequest>, Out = HeightOut>>>,
    id: Option<SystemId<In<TileRequest>, HeightOut>>,
}

impl HeightSystem {
    fn run(&mut self, world: &mut World, req: TileRequest) -> Result<HeightOut, String> {
        let id = match (self.id, self.system.take()) {
            (Some(id), _) => id,
            (None, Some(system)) => {
                let id = world.register_boxed_system(system);
                self.id = Some(id);
                id
            }
            (None, None) => return Err("proveedor de alturas sin sistema".into()),
        };
        world.run_system_with(id, req).map_err(|e| e.to_string())
    }

    fn system_entity(&self) -> Option<Entity> {
        self.id.map(|id| id.entity())
    }
}

/*
|------------------------------------------------------------------------------------------------------------------------|
|-------------------------------------------------------|PETICIÓN|-------------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

/// Pide las alturas de UN tile a su planeta. Si las hay, inserta `TileHeights`
/// (=> se regenera el mesh) y devuelve `true`. Si no, saca las alturas viejas (si había).
pub fn request_heights(world: &mut World, tile_entity: Entity) -> bool {
    let Some(req) = build_request(world, tile_entity) else {
        return false; // el tile ya no existe
    };

    let provider = world
        .get_mut::<HeightProvider>(req.planet)
        .and_then(|mut p| p.inner.take());

    let heights = match provider {
        None => None,
        Some(mut provider) => {
            let result = provider.run(world, req);
            // lo devolvemos (salvo que lo hayan reemplazado mientras corría)
            match world.get_mut::<HeightProvider>(req.planet) {
                Some(mut p) if p.inner.is_none() => p.inner = Some(provider),
                _ => {
                    if let Some(e) = provider.system_entity() {
                        world.despawn(e);
                    }
                }
            }
            match result {
                Ok(Some(h)) if height_layout(h.len(), req.resolution).is_some() => Some(h),
                Ok(Some(h)) => {
                    warn!(
                        "HeightProvider devolvió {} alturas para {req:?}; se esperaban {} \
                         (resolution²) o {} (con borde). El tile queda liso.",
                        h.len(),
                        req.vertex_count(),
                        req.vertex_count_with_border()
                    );
                    None
                }
                Ok(None) => None,
                Err(err) => {
                    warn!("HeightProvider falló para {req:?}: {err}. El tile queda liso.");
                    None
                }
            }
        }
    };

    let Ok(mut tile) = world.get_entity_mut(tile_entity) else {
        return false;
    };
    match heights {
        Some(h) => {
            tile.insert(TileHeights(h));
            true
        }
        None => {
            if tile.contains::<TileHeights>() {
                tile.remove::<TileHeights>(); // => mesh liso
            }
            false
        }
    }
}

/*
|------------------------------------------------------------------------------------------------------------------------|
|-----------------------------------------------------|OBSERVADORES|-----------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

/// Alturas nuevas o quitadas => mesh nuevo.
fn on_insert_heights(ev: On<Insert<TileHeights>>, mut commands: Commands) {
    let tile = ev.entity;
    commands.queue(move |world: &mut World| build_tile_mesh(world, tile));
}

fn on_remove_heights(ev: On<Remove<TileHeights>>, mut commands: Commands) {
    let tile = ev.entity;
    // si el tile se está borrando, build_tile_mesh no encuentra nada y no hace nada
    commands.queue(move |world: &mut World| build_tile_mesh(world, tile));
}

/// Tiles (entidades) de un planeta.
fn planet_tiles(
    planet: Entity,
    tiles: &Query<(Entity, &ChildOf), With<Tile>>,
    faces: &Query<&Face>,
) -> Vec<Entity> {
    tiles
        .iter()
        .filter(|(_, c)| faces.get(c.parent()).is_ok_and(|f| f.planet == planet))
        .map(|(e, _)| e)
        .collect()
}

/// Poner/cambiar el proveedor de un planeta que ya tiene tiles => se vuelven a pedir las alturas.
fn on_insert_height_provider(
    ev: On<Insert<HeightProvider>>,
    tiles: Query<(Entity, &ChildOf), With<Tile>>,
    faces: Query<&Face>,
    mut commands: Commands,
) {
    for tile in planet_tiles(ev.entity, &tiles, &faces) {
        commands.queue(move |world: &mut World| {
            request_heights(world, tile);
        });
    }
}

/// Sacar el proveedor => los tiles vuelven a ser lisos.
fn on_remove_height_provider(
    ev: On<Remove<HeightProvider>>,
    tiles: Query<(Entity, &ChildOf), (With<Tile>, With<TileHeights>)>,
    faces: Query<&Face>,
    mut commands: Commands,
) {
    for (tile, child_of) in &tiles {
        if faces
            .get(child_of.parent())
            .is_ok_and(|f| f.planet == ev.entity)
        {
            if let Ok(mut e) = commands.get_entity(tile) {
                e.try_remove::<TileHeights>();
            }
        }
    }
}

/// Al sacar/reemplazar el proveedor (o borrar el planeta) se borra su sistema registrado.
fn on_discard_height_provider(
    ev: On<Discard<HeightProvider>>,
    providers: Query<&HeightProvider>,
    mut commands: Commands,
) {
    let Ok(provider) = providers.get(ev.entity) else {
        return;
    };
    if let Some(system) = provider.inner.as_ref().and_then(|p| p.system_entity()) {
        if let Ok(mut e) = commands.get_entity(system) {
            e.despawn();
        }
    }
}

/*
|------------------------------------------------------------------------------------------------------------------------|
|---------------------------------------------------|CONSULTA DE TERRENO|------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

/// Altura del terreno a partir de los tiles que existen ahora (el más detallado gana).
///
/// ```ignore
/// fn mi_sistema(terrain: PlanetTerrain, ...) {
///     // dirección en el espacio LOCAL del planeta (no hace falta normalizarla)
///     if let Some(h) = terrain.height_at(planet, DVec3::Y) { ... }
/// }
/// ```
#[derive(SystemParam)]
pub struct PlanetTerrain<'w, 's> {
    faces: Query<'w, 's, (Entity, &'static Face)>,
    tiles: Query<'w, 's, (&'static Tile, &'static TileHeights, &'static ChildOf)>,
}

impl PlanetTerrain<'_, '_> {
    /// Altura (unidades locales del planeta, 0 = esfera) en la dirección `local_dir`.
    /// `None` si ningún tile de ahí tiene alturas.
    pub fn height_at(&self, planet: Entity, local_dir: DVec3) -> Option<f32> {
        if local_dir == DVec3::ZERO {
            return None;
        }
        let orientation = face_of_dir(local_dir);
        let (face_entity, _) = self
            .faces
            .iter()
            .find(|(_, f)| f.planet == planet && f.orientation == orientation)?;
        let uv = sphere_to_face_uv_d(orientation, local_dir);
        self.face_height(face_entity, uv)
    }

    /// Altura en el punto `uv` (0..1) de una cara.
    pub fn face_height(&self, face_entity: Entity, uv: DVec2) -> Option<f32> {
        // tile más profundo que contiene el punto
        let (tile, heights) = self
            .tiles
            .iter()
            .filter(|(_, _, c)| c.parent() == face_entity)
            .filter(|(t, _, _)| {
                let n = (1u64 << t.zoom_level) as f64;
                let local = uv * n - DVec2::new(t.position.x as f64, t.position.y as f64);
                (-1e-9..=1.0 + 1e-9).contains(&local.x) && (-1e-9..=1.0 + 1e-9).contains(&local.y)
            })
            .max_by_key(|(t, _, _)| t.zoom_level)
            .map(|(t, h, _)| (t, h))?;
        sample_heights(tile, &heights.0, uv)
    }
}

/// Interpolación bilineal dentro de la grilla de un tile.
pub fn sample_heights(tile: &Tile, heights: &[f32], face_uv: DVec2) -> Option<f32> {
    let res = tile.resolution.max(2) as usize;
    let border = height_layout(heights.len(), res as u32)?;
    let n = (1u64 << tile.zoom_level) as f64;
    let local = (face_uv * n - DVec2::new(tile.position.x as f64, tile.position.y as f64))
        .clamp(DVec2::ZERO, DVec2::ONE);
    let g = local * (res - 1) as f64;
    let (x0, y0) = (
        (g.x.floor() as usize).min(res - 2),
        (g.y.floor() as usize).min(res - 2),
    );
    let (fx, fy) = ((g.x - x0 as f64) as f32, (g.y - y0 as f64) as f32);
    let (stride, off) = if border { (res + 2, 1) } else { (res, 0) };
    let h = |x: usize, y: usize| heights[(y + off) * stride + x + off];
    let top = h(x0, y0) + (h(x0 + 1, y0) - h(x0, y0)) * fx;
    let bottom = h(x0, y0 + 1) + (h(x0 + 1, y0 + 1) - h(x0, y0 + 1)) * fx;
    Some(top + (bottom - top) * fy)
}

/*
|------------------------------------------------------------------------------------------------------------------------|
|--------------------------------------------------------|PLUGIN|--------------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

pub fn height_provider_plugin(app: &mut App) {
    app.add_observer(on_insert_heights)
        .add_observer(on_remove_heights)
        .add_observer(on_insert_height_provider)
        .add_observer(on_remove_height_provider)
        .add_observer(on_discard_height_provider);
}
