/*
|------------------------------------------------------------------------------------------------------------------------|
|---------------------------------------------------|PROVEEDOR DE TILES|-------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

//! La "entrada de llamadas" de los tiles.
//!
//! Cada vez que se crea un tile, el planeta hace una PETICIÓN (`TileRequest`) a una
//! función tuya, y esa función devuelve el MATERIAL del tile. La función es un sistema
//! normal de Bevy, así que puede pedir lo que necesite (`AssetServer`, `Assets<Image>`,
//! recursos propios, queries...):
//!
//! ```ignore
//! fn mis_tiles(
//!     In(req): In<TileRequest>,                 // cara, x, y, zoom (+ ayudas)
//!     mut materials: ResMut<Assets<StandardMaterial>>,
//! ) -> Handle<StandardMaterial> {               // o TileResponse<M> / cualquier Material
//!     materials.add(Color::hsl(req.zoom as f32 * 40.0, 0.7, 0.5))
//! }
//!
//! commands.spawn((Planet::new(50.0), TileProvider::new(mis_tiles)));
//! ```
//!
//! * Sin `TileProvider`, el planeta usa los colores de debug por nivel (`TileMaterials`).
//! * Cambiar el `TileProvider` de un planeta vuelve a pedir TODOS sus tiles.
//! * Carga asíncrona (imágenes): devolvé `TileResponse::new(material).wait_for(&imagen)`.
//!   El tile nuevo queda oculto, y el tile viejo (padre o hijos) sigue visible hasta que
//!   TODOS los tiles nuevos de esa cara estén listos => nunca se ven agujeros.
//! * Generación propia en otro hilo: insertá `TileHold` en `req.tile` y sacalo cuando termines.

use std::marker::PhantomData;

use bevy::{
    asset::UntypedAssetId,
    ecs::system::SystemId,
    math::{DVec2, DVec3, U64Vec2},
    prelude::*,
};

use super::{
    face::{CubeFace, Face},
    mesh::{cube_point_d, spherize_d},
    tile::{Tile, TileMaterials},
};

/*
|------------------------------------------------------------------------------------------------------------------------|
|-------------------------------------------------------|PETICIÓN|-------------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

/// Lo que recibe tu función por cada tile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TileRequest {
    /// Cara del cubo.
    pub face: CubeFace,
    /// Coordenada x del tile en su nivel (0 .. 2^zoom - 1), sobre el eje u de la cara.
    pub x: u64,
    /// Coordenada y del tile en su nivel (0 .. 2^zoom - 1), sobre el eje v de la cara.
    pub y: u64,
    /// Nivel de zoom (profundidad del quadtree, empieza en 1).
    pub zoom: u8,

    // ---- extras, por si los necesitás ----
    /// Entidad del tile (para insertarle cosas, p. ej. `TileHold`).
    pub tile: Entity,
    /// Entidad de la cara.
    pub face_entity: Entity,
    /// Entidad del planeta.
    pub planet: Entity,
    /// Radio del planeta.
    pub radius: f32,
    /// Vértices por lado de la grilla del tile (`LodSettings::resolution`).
    /// Un `HeightProvider` tiene que devolver `resolution * resolution` alturas.
    pub resolution: u32,
}

impl TileRequest {
    pub fn coord(&self) -> U64Vec2 {
        U64Vec2::new(self.x, self.y)
    }

    /// Tiles por lado de la cara en este nivel (2^zoom).
    pub fn tiles_per_side(&self) -> u64 {
        1u64 << self.zoom
    }

    /// uv 0..1 DENTRO del tile (como el UV_0 del mesh) -> uv 0..1 sobre la cara entera.
    pub fn face_uv(&self, local_uv: Vec2) -> Vec2 {
        let n = self.tiles_per_side() as f64;
        Vec2::new(
            ((self.x as f64 + local_uv.x as f64) / n) as f32,
            ((self.y as f64 + local_uv.y as f64) / n) as f32,
        )
    }

    /// uv 0..1 DENTRO del tile -> dirección unitaria sobre la esfera (espacio local del planeta).
    /// Ideal para ruido procedural: es continuo entre tiles, caras y niveles (sin costuras).
    pub fn sphere_dir(&self, local_uv: Vec2) -> Vec3 {
        self.sphere_dir_f64(local_uv.as_dvec2()).as_vec3()
    }

    /// Igual que `sphere_dir` pero en f64. Usalo en planetas grandes / zoom profundo:
    /// en f32 la dirección solo distingue ~0,5 m sobre la Tierra.
    pub fn sphere_dir_f64(&self, local_uv: DVec2) -> DVec3 {
        let n = self.tiles_per_side() as f64;
        let u = (self.x as f64 + local_uv.x) / n;
        let v = (self.y as f64 + local_uv.y) / n;
        spherize_d(cube_point_d(self.face, u * 2.0 - 1.0, v * 2.0 - 1.0)).normalize()
    }

    /// Tamaño aproximado del tile sobre la superficie (mismas unidades que el radio).
    pub fn size(&self) -> f64 {
        self.radius as f64 * std::f64::consts::FRAC_PI_2 / self.tiles_per_side() as f64
    }

    /// Cantidad de vértices de la grilla (= largo del array de alturas): `resolution²`.
    pub fn vertex_count(&self) -> usize {
        (self.resolution * self.resolution) as usize
    }

    /// uv 0..1 DENTRO del tile del vértice `i` de la grilla (orden fila por fila:
    /// `i = pv * resolution + pu`). Es exactamente el UV_0 de ese vértice en el mesh.
    pub fn vertex_uv(&self, i: usize) -> DVec2 {
        let res = self.resolution.max(2) as usize;
        let last = (res - 1) as f64;
        DVec2::new((i % res) as f64 / last, (i / res) as f64 / last)
    }

    /// Dirección sobre la esfera (f64) del vértice `i`. Atajo para alturas procedurales:
    /// `(0..req.vertex_count()).map(|i| ruido(req.vertex_dir(i))).collect()`.
    pub fn vertex_dir(&self, i: usize) -> DVec3 {
        self.sphere_dir_f64(self.vertex_uv(i))
    }

    /// OPCIONAL: grilla con 1 vértice extra de borde por lado => `(resolution + 2)²` alturas.
    /// El borde solo se usa para calcular las normales => iluminación sin costuras entre tiles.
    pub fn vertex_count_with_border(&self) -> usize {
        let n = self.resolution as usize + 2;
        n * n
    }

    /// uv del vértice `i` de la grilla CON borde (puede ser < 0 o > 1 en el borde).
    pub fn vertex_uv_with_border(&self, i: usize) -> DVec2 {
        let n = self.resolution.max(2) as usize + 2;
        let last = (self.resolution.max(2) - 1) as f64;
        DVec2::new(((i % n) as f64 - 1.0) / last, ((i / n) as f64 - 1.0) / last)
    }

    /// Dirección sobre la esfera del vértice `i` de la grilla CON borde.
    pub fn vertex_dir_with_border(&self, i: usize) -> DVec3 {
        self.sphere_dir_f64(self.vertex_uv_with_border(i))
    }

    /// Nombre corto de la cara, útil para rutas de archivos ("up", "front", ...).
    pub fn face_name(&self) -> &'static str {
        match self.face {
            CubeFace::Up => "up",
            CubeFace::Down => "down",
            CubeFace::Front => "front",
            CubeFace::Back => "back",
            CubeFace::Left => "left",
            CubeFace::Right => "right",
        }
    }
}

/*
|------------------------------------------------------------------------------------------------------------------------|
|-------------------------------------------------------|RESPUESTA|------------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

/// Lo que devuelve tu función: el material y (opcional) assets a esperar antes de mostrarlo.
pub struct TileResponse<M: Material> {
    pub material: Handle<M>,
    /// Assets que tienen que terminar de cargar (o fallar) antes de mostrar el tile.
    /// Solo sirve para assets cargados con `AssetServer::load`.
    pub wait_for: Vec<UntypedAssetId>,
}

impl<M: Material> TileResponse<M> {
    pub fn new(material: Handle<M>) -> Self {
        Self {
            material,
            wait_for: Vec::new(),
        }
    }

    /// Espera a que este asset (p. ej. la textura) esté cargado antes de mostrar el tile.
    pub fn wait_for<A: Asset>(mut self, handle: &Handle<A>) -> Self {
        self.wait_for.push(handle.id().untyped());
        self
    }
}

/// Tipos que una función de tiles puede devolver: `Handle<M>` o `TileResponse<M>`.
pub trait IntoTileResponse: 'static {
    type Material: Material;
    fn into_tile_response(self) -> TileResponse<Self::Material>;
}

impl<M: Material> IntoTileResponse for Handle<M> {
    type Material = M;
    fn into_tile_response(self) -> TileResponse<M> {
        TileResponse::new(self)
    }
}

impl<M: Material> IntoTileResponse for TileResponse<M> {
    type Material = M;
    fn into_tile_response(self) -> TileResponse<M> {
        self
    }
}

/*
|------------------------------------------------------------------------------------------------------------------------|
|-----------------------------------------------------|COMPONENTES|------------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

/// La función de tiles de un planeta. Ponelo en la MISMA entidad que `Planet`.
#[derive(Component)]
pub struct TileProvider {
    inner: Option<Box<dyn ErasedProvider>>,
}

impl TileProvider {
    /// `system`: cualquier sistema `fn(In<TileRequest>, ...) -> Handle<M> | TileResponse<M>`.
    pub fn new<R, S, Marker>(system: S) -> Self
    where
        R: IntoTileResponse,
        S: IntoSystem<In<TileRequest>, R, Marker>,
    {
        Self {
            inner: Some(Box::new(TypedProvider::<R> {
                system: Some(Box::new(IntoSystem::into_system(system))),
                id: None,
                _marker: PhantomData,
            })),
        }
    }
}

/// Tile creado pero todavía NO mostrado (esperando su material / sus assets).
#[derive(Component, Debug)]
pub struct TilePending {
    /// Momento en que se creó (segundos desde el inicio).
    pub since: f32,
    /// Ya se ejecutó la función del proveedor.
    pub answered: bool,
    /// Assets que faltan cargar.
    pub wait_for: Vec<UntypedAssetId>,
}

impl TilePending {
    pub fn new(since: f32) -> Self {
        Self {
            since,
            answered: false,
            wait_for: Vec::new(),
        }
    }
}

/// Tile que ya salió del quadtree pero sigue visible hasta que sus reemplazos estén listos.
#[derive(Component, Debug, Default)]
pub struct TileRetiring;

/// Mientras un tile tenga esto, NO se considera listo. Para generación asíncrona propia.
#[derive(Component, Debug, Default)]
pub struct TileHold;

/// Recuerda cómo sacar el material actual del tile (puede ser de cualquier tipo `M`).
#[derive(Component)]
pub(crate) struct AppliedTileMaterial(fn(&mut EntityWorldMut));

fn remove_material<M: Material>(entity: &mut EntityWorldMut) {
    entity.remove::<MeshMaterial3d<M>>();
}

/// Ajustes del streaming de tiles.
#[derive(Resource, Clone, Copy, Debug)]
pub struct TileStreamingSettings {
    /// Si los tiles nuevos tardan más que esto (segundos), se muestran igual.
    pub swap_timeout_secs: f32,
}

impl Default for TileStreamingSettings {
    fn default() -> Self {
        Self {
            swap_timeout_secs: 2.0,
        }
    }
}

/*
|------------------------------------------------------------------------------------------------------------------------|
|---------------------------------------------------|PROVEEDOR (interno)|------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

/// Borra el tipo de material para poder guardar cualquier proveedor en el mismo componente.
trait ErasedProvider: Send + Sync + 'static {
    /// Ejecuta la función, inserta el material en el tile y devuelve los assets a esperar.
    fn run(&mut self, world: &mut World, req: TileRequest) -> Result<Vec<UntypedAssetId>, String>;
    /// Entidad del sistema registrado (para limpiarlo).
    fn system_entity(&self) -> Option<Entity>;
}

struct TypedProvider<R: IntoTileResponse> {
    /// Sistema sin registrar (se registra la primera vez que se usa).
    system: Option<Box<dyn System<In = In<TileRequest>, Out = R>>>,
    id: Option<SystemId<In<TileRequest>, R>>,
    _marker: PhantomData<fn() -> R>,
}

impl<R: IntoTileResponse> ErasedProvider for TypedProvider<R> {
    fn run(&mut self, world: &mut World, req: TileRequest) -> Result<Vec<UntypedAssetId>, String> {
        let id = match (self.id, self.system.take()) {
            (Some(id), _) => id,
            (None, Some(system)) => {
                let id = world.register_boxed_system(system);
                self.id = Some(id);
                id
            }
            (None, None) => return Err("proveedor sin sistema".into()),
        };

        let response = world
            .run_system_with(id, req)
            .map_err(|e| e.to_string())?
            .into_tile_response();

        apply_material(world, req.tile, response.material);
        Ok(response.wait_for)
    }

    fn system_entity(&self) -> Option<Entity> {
        self.id.map(|id| id.entity())
    }
}

/// Pone el material en el tile, sacando antes el anterior (aunque sea de otro tipo).
fn apply_material<M: Material>(world: &mut World, tile: Entity, material: Handle<M>) {
    let Ok(mut entity) = world.get_entity_mut(tile) else {
        return; // el tile se borró mientras tanto
    };
    if let Some(AppliedTileMaterial(remove)) = entity.take::<AppliedTileMaterial>() {
        remove(&mut entity);
    }
    entity.insert((
        MeshMaterial3d(material),
        AppliedTileMaterial(remove_material::<M>),
    ));
}

/// Material por defecto (colores de debug por nivel) cuando no hay proveedor.
fn apply_default_material(world: &mut World, req: TileRequest) {
    let handle = world.resource_scope(|world, mut tile_materials: Mut<TileMaterials>| {
        let mut materials = world.resource_mut::<Assets<StandardMaterial>>();
        tile_materials.get(req.zoom, &mut materials)
    });
    apply_material(world, req.tile, handle);
}

/*
|------------------------------------------------------------------------------------------------------------------------|
|-------------------------------------------------------|PETICIÓN|-------------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

/// Arma la petición de un tile (necesita que el tile ya tenga `ChildOf` a su cara).
pub fn build_request(world: &World, tile_entity: Entity) -> Option<TileRequest> {
    let tile = world.get::<Tile>(tile_entity)?;
    let face_entity = world.get::<ChildOf>(tile_entity)?.parent();
    let face = world.get::<Face>(face_entity)?;
    Some(TileRequest {
        face: tile.orientation,
        x: tile.position.x,
        y: tile.position.y,
        zoom: tile.zoom_level,
        tile: tile_entity,
        face_entity,
        planet: face.planet,
        radius: face.radius,
        resolution: tile.resolution.max(2) as u32,
    })
}

/// Hace la petición de UN tile y aplica la respuesta. Se usa como comando:
/// `commands.queue(move |world: &mut World| request_tile(world, tile))`.
pub fn request_tile(world: &mut World, tile_entity: Entity) {
    let Some(req) = build_request(world, tile_entity) else {
        return; // el tile ya no existe
    };

    // sacamos el proveedor del planeta mientras corre (necesita &mut World)
    let provider = world
        .get_mut::<TileProvider>(req.planet)
        .and_then(|mut p| p.inner.take());

    let wait_for = match provider {
        None => {
            apply_default_material(world, req);
            Vec::new()
        }
        Some(mut provider) => {
            let result = provider.run(world, req);
            // lo devolvemos (salvo que lo hayan reemplazado mientras corría)
            match world.get_mut::<TileProvider>(req.planet) {
                Some(mut p) if p.inner.is_none() => p.inner = Some(provider),
                _ => {
                    if let Some(e) = provider.system_entity() {
                        world.despawn(e);
                    }
                }
            }
            match result {
                Ok(wait_for) => wait_for,
                Err(err) => {
                    warn!("TileProvider falló para {req:?}: {err}. Uso el material por defecto.");
                    apply_default_material(world, req);
                    Vec::new()
                }
            }
        }
    };

    if let Some(mut pending) = world.get_mut::<TilePending>(tile_entity) {
        pending.answered = true;
        pending.wait_for = wait_for;
    }
}

/*
|------------------------------------------------------------------------------------------------------------------------|
|-----------------------------------------------------|OBSERVADORES|-----------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

/// Si se pone/cambia el proveedor de un planeta que ya tiene tiles, se vuelven a pedir todos.
fn on_insert_provider(
    ev: On<Insert<TileProvider>>,
    tiles: Query<(Entity, &ChildOf), With<Tile>>,
    faces: Query<&Face>,
    mut commands: Commands,
) {
    let planet = ev.entity;
    for (tile_entity, child_of) in &tiles {
        if faces
            .get(child_of.parent())
            .is_ok_and(|f| f.planet == planet)
        {
            commands.queue(move |world: &mut World| request_tile(world, tile_entity));
        }
    }
}

/// Al sacar el proveedor (o borrar el planeta) se borra su sistema registrado.
fn on_discard_provider(
    ev: On<Discard<TileProvider>>,
    providers: Query<&TileProvider>,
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
|-------------------------------------------------------|SISTEMAS|-------------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

/// ¿Ya se puede mostrar este tile?
fn is_ready(pending: &TilePending, held: bool, asset_server: Option<&AssetServer>) -> bool {
    if !pending.answered || held {
        return false;
    }
    let Some(server) = asset_server else {
        return true;
    };
    pending.wait_for.iter().all(|&id| {
        match server.get_recursive_dependency_load_state(id) {
            None => true, // el AssetServer no lo conoce (p. ej. creado con Assets::add)
            Some(state) => state.is_loaded() || state.is_failed(),
        }
    })
}

/// Por cara: cuando TODOS los tiles nuevos están listos (o se pasó el timeout),
/// se muestran juntos y se borran los viejos en el mismo frame => sin agujeros ni parpadeo.
fn swap_ready_tiles(
    time: Res<Time>,
    settings: Res<TileStreamingSettings>,
    asset_server: Option<Res<AssetServer>>,
    pending: Query<(Entity, &TilePending, &ChildOf, Has<TileHold>)>,
    retiring: Query<(Entity, &ChildOf), With<TileRetiring>>,
    mut visibility: Query<&mut Visibility>,
    mut commands: Commands,
) {
    use bevy::platform::collections::HashMap;

    #[derive(Default)]
    struct FaceState {
        all_ready: bool,
        oldest: f32,
        pending: Vec<Entity>,
        retiring: Vec<Entity>,
    }

    let now = time.elapsed_secs();
    let server = asset_server.as_deref();
    let mut by_face: HashMap<Entity, FaceState> = HashMap::default();
    let new_state = || FaceState {
        all_ready: true,
        oldest: f32::MAX,
        ..default()
    };

    for (entity, p, child_of, held) in &pending {
        let state = by_face.entry(child_of.parent()).or_insert_with(new_state);
        state.all_ready &= is_ready(p, held, server);
        state.oldest = state.oldest.min(p.since);
        state.pending.push(entity);
    }
    for (entity, child_of) in &retiring {
        let state = by_face.entry(child_of.parent()).or_insert_with(new_state);
        state.retiring.push(entity);
    }

    for state in by_face.into_values() {
        let timed_out = now - state.oldest > settings.swap_timeout_secs;
        if !(state.all_ready || timed_out) {
            continue;
        }
        for entity in state.pending {
            if let Ok(mut v) = visibility.get_mut(entity) {
                *v = Visibility::Inherited;
            }
            commands.entity(entity).remove::<TilePending>();
        }
        for entity in state.retiring {
            commands.entity(entity).despawn();
        }
    }
}

/*
|------------------------------------------------------------------------------------------------------------------------|
|--------------------------------------------------------|PLUGIN|--------------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

/// Set del intercambio de tiles (corre después del LOD).
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct TileSwapSet;

pub fn tile_provider_plugin(app: &mut App) {
    app.init_resource::<TileStreamingSettings>()
        .add_observer(on_insert_provider)
        .add_observer(on_discard_provider)
        .add_systems(
            Update,
            swap_ready_tiles
                .in_set(TileSwapSet)
                .after(super::lod::QscLodSet),
        );
}
