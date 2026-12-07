/*
|------------------------------------------------------------------------------------------------------------------------|
|----------------------------------------------------|CARA DEL CUBO|-----------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

use bevy::{math::U64Vec2, prelude::*};

use spatialtree::*;

use super::{
    planet::{LodSettings, Planet},
    tile::Tile,
    tile_provider::{TilePending, TileRetiring},
};

#[derive(PartialEq, Eq, Hash, Clone, Copy, Debug)]
pub enum CubeFace {
    Up,
    Down,
    Front,
    Back,
    Left,
    Right,
}

impl CubeFace {
    pub const ALL: [CubeFace; 6] = [
        CubeFace::Up,
        CubeFace::Down,
        CubeFace::Front,
        CubeFace::Back,
        CubeFace::Left,
        CubeFace::Right,
    ];

    /// Base local de la cara: (normal, eje_u, eje_v), con eje_u × eje_v = normal.
    ///   Up    = (d_v,  1,  d_u)     Down  = (d_u, -1, d_v)
    ///   Front = (d_u, d_v,  1)      Back  = (d_v, d_u, -1)
    ///   Left  = ( 1,  d_u, d_v)     Right = (-1, d_v, d_u)
    /// La usan el mesh (`cube_point`) y el LOD (`sphere_to_face_uv`): una sola fuente de verdad.
    pub fn basis(self) -> (Vec3, Vec3, Vec3) {
        match self {
            CubeFace::Up => (Vec3::Y, Vec3::Z, Vec3::X),
            CubeFace::Down => (Vec3::NEG_Y, Vec3::X, Vec3::Z),
            CubeFace::Front => (Vec3::Z, Vec3::X, Vec3::Y),
            CubeFace::Back => (Vec3::NEG_Z, Vec3::Y, Vec3::X),
            CubeFace::Left => (Vec3::X, Vec3::Y, Vec3::Z),
            CubeFace::Right => (Vec3::NEG_X, Vec3::Z, Vec3::Y),
        }
    }
}

/*
|------------------------------------------------------------------------------------------------------------------------|
|-----------------------------------------------------|COMPONENTES|------------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

/// Una de las 6 caras. Es hija del planeta y padre de sus tiles.
#[derive(Component, Clone, Debug)]
#[require(Transform, Visibility)]
pub struct Face {
    pub orientation: CubeFace,
    pub radius: f32,
    pub lod: LodSettings,
    /// Planeta al que pertenece (también es su `ChildOf`).
    pub planet: Entity,
}

impl Face {
    pub fn new(orientation: CubeFace, radius: f32, lod: LodSettings, planet: Entity) -> Self {
        Self {
            orientation,
            radius,
            lod,
            planet,
        }
    }
}

/// Clave de un tile dentro del quadtree: pos = [x, y], depth = nivel.
pub type TileKey = QuadVec<u64>;

/// Un quadtree por cara. El dato guardado en cada hoja es la Entity del tile,
/// así cuando el tree expulsa una hoja sabemos exactamente qué entidad borrar.
///
/// IMPORTANTE (cómo funciona `spatialtree::lod_update`):
/// * Solo las HOJAS tienen chunk. Cuando un nodo se subdivide, su chunk se expulsa
///   (evict) y se crean los 4 hijos => nunca hay tiles superpuestos.
/// * La `depth` de cada objetivo es el nivel MÁXIMO que se genera a su alrededor.
///   Por eso la profundidad del objetivo depende de la distancia de la cámara:
///   ese es el "zoom".
#[derive(Component)]
pub struct FaceQuadTree {
    tree: QuadTree<Entity, TileKey>,
    /// Últimos objetivos (ya discretizados a celda). Si no cambian, no se recalcula nada.
    last_targets: Option<Vec<TileKey>>,
}

impl Default for FaceQuadTree {
    fn default() -> Self {
        Self {
            tree: QuadTree::new(),
            last_targets: None,
        }
    }
}

impl FaceQuadTree {
    /// Convierte uv (0..1) en la celda que lo contiene en el nivel `depth`.
    /// Se hace a mano porque `from_float_coords(1.0)` se sale de rango (pos debe ser < 2^depth).
    pub fn uv_to_key(uv: Vec2, depth: u8) -> TileKey {
        let n = 1u64 << depth;
        let to_cell = |v: f32| ((v.clamp(0.0, 1.0) as f64 * n as f64) as u64).min(n - 1);
        QuadVec::new([to_cell(uv.x), to_cell(uv.y)], depth)
    }

    /// Cantidad de tiles (hojas) que tiene ahora la cara.
    pub fn tile_count(&self) -> usize {
        self.tree.get_num_chunks()
    }
}

/*
|------------------------------------------------------------------------------------------------------------------------|
|-------------------------------------------------------|EVENTOS|--------------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

/// Un punto de interés sobre la cara: alrededor de `uv` se genera detalle hasta `depth`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LodPoint {
    /// uv 0..1 sobre la cara.
    pub uv: Vec2,
    /// Nivel de zoom deseado en ese punto (se limita a `max_depth` de la cara).
    pub depth: u8,
}

/// ENTRADA: evento dirigido a UNA cara.
/// `targets` vacío = la cara no tiene objetivo (vuelve a los 4 tiles base).
/// Lo emite `lod::emit_face_lod_targets` cada frame, pero podés emitirlo vos también.
#[derive(EntityEvent, Clone, Debug)]
pub struct FaceLodTarget {
    pub entity: Entity, // la entidad Face
    pub targets: Vec<LodPoint>,
}

/// SALIDA: "estos tiles cambiaron" para UNA cara (para quien quiera escucharlo,
/// p. ej. para generar colisiones). `added` ya existen (ocultos hasta estar listos);
/// `removed` salieron del quadtree (pueden seguir visibles un rato como `TileRetiring`).
#[derive(EntityEvent, Clone, Debug)]
pub struct FaceTilesChanged {
    pub entity: Entity, // la entidad Face
    pub removed: Vec<TileChange>,
    pub added: Vec<TileChange>,
}

#[derive(Clone, Copy, Debug)]
pub struct TileChange {
    pub entity: Entity,
    pub coord: U64Vec2,
    pub depth: u8,
}

impl TileChange {
    fn new(entity: Entity, key: TileKey) -> Self {
        Self {
            entity,
            coord: U64Vec2::new(key.pos[0], key.pos[1]),
            depth: key.depth,
        }
    }

    /// Esquina mínima del tile en uv (0..1) de la cara.
    pub fn uv_min(&self) -> Vec2 {
        self.coord.as_vec2() * self.uv_size()
    }

    /// Tamaño del tile en uv.
    pub fn uv_size(&self) -> f32 {
        1.0 / (1u64 << self.depth) as f32
    }
}

/*
|------------------------------------------------------------------------------------------------------------------------|
|-------------------------------------------------------|OBSERVER|-------------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

/// Al spawnear una cara: se crea su quadtree con los 4 tiles base (depth 1).
fn on_add_face(
    ev: On<Add<Face>>,
    faces: Query<&Face>,
    pending: Query<(), With<TilePending>>,
    time: Res<Time>,
    mut commands: Commands,
) {
    let face_entity = ev.entity;
    let Ok(face) = faces.get(face_entity) else {
        return;
    };

    let mut quadtree = FaceQuadTree::default();
    let ctx = RebuildCtx {
        now: time.elapsed_secs(),
        pending: &pending,
    };
    let initial = rebuild_lod(
        face_entity,
        face,
        &mut quadtree,
        Vec::new(),
        &ctx,
        &mut commands,
    );
    commands.entity(face_entity).insert(quadtree);

    if let Some(changed) = initial {
        commands.trigger(changed);
    }
}

/// Recibe los objetivos, actualiza el quadtree y crea/borra los tiles que cambiaron.
fn on_face_lod_target(
    ev: On<FaceLodTarget>,
    mut faces: Query<(&Face, &mut FaceQuadTree)>,
    pending: Query<(), With<TilePending>>,
    time: Res<Time>,
    mut commands: Commands,
) {
    let face_entity = ev.entity;
    let Ok((face, mut quadtree)) = faces.get_mut(face_entity) else {
        return; // la cara todavía no tiene quadtree (se agrega con commands)
    };

    let mut targets: Vec<TileKey> = ev
        .targets
        .iter()
        .map(|t| FaceQuadTree::uv_to_key(t.uv, t.depth.clamp(1, face.lod.max_depth)))
        .collect();
    targets.sort_by(|a, b| (a.depth, a.pos).cmp(&(b.depth, b.pos)));
    targets.dedup();

    if quadtree.last_targets.as_ref() == Some(&targets) {
        return; // mismas celdas => nada que hacer
    }

    let ctx = RebuildCtx {
        now: time.elapsed_secs(),
        pending: &pending,
    };
    if let Some(changed) = rebuild_lod(
        face_entity,
        face,
        &mut quadtree,
        targets,
        &ctx,
        &mut commands,
    ) {
        commands.trigger(changed);
    }
}

/// Datos que necesita `rebuild_lod` además de la cara.
struct RebuildCtx<'a, 'w, 's> {
    now: f32,
    pending: &'a Query<'w, 's, (), With<TilePending>>,
}

/// Corre `lod_update`:
/// * los tiles nuevos nacen OCULTOS y con `TilePending` (el mesh y la petición al
///   `TileProvider` los hace `tile::on_add_tile`),
/// * los que el árbol expulsó pasan a `TileRetiring`: siguen visibles hasta que sus
///   reemplazos estén listos (`tile_provider::swap_ready_tiles`). Si nunca llegaron a
///   mostrarse, se borran directamente.
///
/// Devuelve el evento de salida si algo cambió.
fn rebuild_lod(
    face_entity: Entity,
    face: &Face,
    quadtree: &mut FaceQuadTree,
    targets: Vec<TileKey>,
    ctx: &RebuildCtx,
    commands: &mut Commands,
) -> Option<FaceTilesChanged> {
    let mut added = Vec::new();
    let mut removed = Vec::new();

    quadtree.tree.lod_update(
        &targets,
        face.lod.detail,
        // hoja nueva => tile nuevo, hijo de la cara
        |pos| {
            let tile = Tile::new(
                face.orientation,
                U64Vec2::new(pos.pos[0], pos.pos[1]),
                pos.depth,
                face.lod.resolution,
                face.radius,
            );
            let tile_entity = commands
                .spawn((
                    tile,
                    ChildOf(face_entity),
                    TilePending::new(ctx.now),
                    Visibility::Hidden,
                ))
                .id();
            added.push(TileChange::new(tile_entity, pos));
            tile_entity
        },
        // hoja expulsada (se subdividió o se unió con sus hermanas)
        |pos, tile_entity| removed.push(TileChange::new(tile_entity, pos)),
    );

    // Al despawnear, el Handle<Mesh> se suelta y Bevy libera el asset solo.
    for old in &removed {
        let Ok(mut e) = commands.get_entity(old.entity) else {
            continue;
        };
        if ctx.pending.contains(old.entity) {
            e.despawn(); // nunca se mostró: nadie lo extraña
        } else {
            e.insert(TileRetiring); // visible hasta que lleguen sus reemplazos
        }
    }

    quadtree.last_targets = Some(targets);

    if added.is_empty() && removed.is_empty() {
        return None;
    }
    Some(FaceTilesChanged {
        entity: face_entity,
        removed,
        added,
    })
}

/*
|------------------------------------------------------------------------------------------------------------------------|
|-----------------------------------------------------|HERRAMIENTAS|-----------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

pub fn spawn_face(
    planet_entity: Entity,
    orientation: CubeFace,
    planet: &Planet,
    commands: &mut Commands,
) -> Entity {
    commands
        .spawn((
            Name::new(format!("Face {orientation:?}")),
            Face::new(orientation, planet.radius, planet.lod, planet_entity),
            ChildOf(planet_entity),
        ))
        .id()
}

/*
|------------------------------------------------------------------------------------------------------------------------|
|--------------------------------------------------------|PLUGIN|--------------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

pub fn face_plugin(app: &mut App) {
    app.add_observer(on_add_face)
        .add_observer(on_face_lod_target);
}
