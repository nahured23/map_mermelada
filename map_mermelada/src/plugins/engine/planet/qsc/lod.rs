/*
|------------------------------------------------------------------------------------------------------------------------|
|---------------------------------------------------------|LOD|----------------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

//! Decide CUÁNTO detalle necesita cada cara y DÓNDE.
//!
//! Para cada cara y cada observador (cámara):
//! 1. Se busca el punto de la cara más cercano al observador.
//!    * Si la línea centro -> cámara atraviesa la cara: inversa exacta de `spherize`.
//!    * Si no (caras vecinas): proyección gnomónica recortada al borde de la cara.
//!      Así las caras vecinas también se subdividen cerca de la arista y no quedan saltos.
//! 2. La altura de la cámara sobre ese punto define el nivel de zoom:
//!    cuanto más cerca, más profundo (cada vez que la altura se divide por 2, +1 nivel).
//! 3. Se emite `FaceLodTarget` y el quadtree de la cara hace el resto.

use std::f32::consts::FRAC_PI_2;

use bevy::prelude::*;

use super::{
    face::{Face, FaceLodTarget, LodPoint},
    height_provider::PlanetTerrain,
    mesh::{cube_point, cubize_pair, spherize},
    planet::LodSettings,
};

/// Marca opcional: si alguna entidad la tiene, SOLO esas entidades generan detalle.
/// Si ninguna la tiene, se usan todas las cámaras 3D activas.
#[derive(Component, Default, Clone, Copy, Debug)]
pub struct LodViewer;

/// Opciones de depuración (tecla G = gizmos).
#[derive(Resource, Default, Clone, Copy, Debug)]
pub struct QscDebug {
    /// Dibuja el punto de cada cara que está generando detalle.
    pub gizmos: bool,
}

/*
|------------------------------------------------------------------------------------------------------------------------|
|-----------------------------------------------------|HERRAMIENTAS|-----------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

/// Nivel de zoom para una altura dada.
/// Un tile de nivel d mide aprox. (π/2 · radio) / 2^d; se busca que mida ≈ altura / quality.
pub fn target_depth(altitude: f32, radius: f32, lod: &LodSettings) -> u8 {
    let face_arc = radius * FRAC_PI_2;
    let altitude = altitude.max(radius * 1e-7).max(f32::MIN_POSITIVE);
    let d = (face_arc * lod.quality / altitude).log2().floor() as i32 + 1;
    d.clamp(1, lod.max_depth as i32) as u8
}

/// Punto de la cara más cercano a `local_viewer` (espacio local del planeta).
/// `ground(uv)` = altura del terreno en ese punto de la cara (0 si es una esfera lisa):
/// con relieve, el detalle depende de la altura sobre el TERRENO, no sobre la esfera.
/// Devuelve el objetivo de LOD y el punto de superficie (local) usado.
/// `None` si la cara está del otro lado del planeta.
pub fn face_lod_point(
    face: &Face,
    local_viewer: Vec3,
    ground: impl Fn(Vec2) -> f32,
) -> Option<(LodPoint, Vec3)> {
    let dir = local_viewer.try_normalize()?;
    let (normal, u_axis, v_axis) = face.orientation.basis();

    let dn = dir.dot(normal);
    if dn <= 1e-4 {
        return None; // la cara mira para el otro lado
    }

    let major = dir.abs().max_element();
    let (a, b) = if dn >= major - 1e-6 {
        // la línea centro -> cámara atraviesa ESTA cara: inversa exacta
        cubize_pair(dir.dot(u_axis), dir.dot(v_axis))
    } else {
        // cara vecina: proyección sobre el plano de la cara, recortada al borde
        (
            (dir.dot(u_axis) / dn).clamp(-1.0, 1.0),
            (dir.dot(v_axis) / dn).clamp(-1.0, 1.0),
        )
    };

    let uv = Vec2::new((a + 1.0) * 0.5, (b + 1.0) * 0.5);
    let surface = spherize(cube_point(face.orientation, a, b)) * (face.radius + ground(uv));
    let altitude = local_viewer.distance(surface);
    let depth = target_depth(altitude, face.radius, &face.lod);

    Some((LodPoint { uv, depth }, surface))
}

/*
|------------------------------------------------------------------------------------------------------------------------|
|-------------------------------------------------------|SISTEMAS|-------------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

/// Posiciones (mundo) de los observadores que generan detalle.
fn viewer_positions(
    marked: &Query<&GlobalTransform, With<LodViewer>>,
    cameras: &Query<(&Camera, &GlobalTransform), With<Camera3d>>,
) -> Vec<Vec3> {
    if marked.is_empty() {
        cameras
            .iter()
            .filter(|(camera, _)| camera.is_active)
            .map(|(_, t)| t.translation())
            .collect()
    } else {
        marked.iter().map(|t| t.translation()).collect()
    }
}

/// Junta las posiciones de los observadores y le manda a cada cara sus objetivos.
pub fn emit_face_lod_targets(
    marked: Query<&GlobalTransform, With<LodViewer>>,
    cameras: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    faces: Query<(Entity, &Face, &GlobalTransform)>,
    terrain: PlanetTerrain,
    mut commands: Commands,
) {
    let viewers = viewer_positions(&marked, &cameras);

    for (face_entity, face, face_transform) in &faces {
        // Los observadores en el espacio local de la cara (soporta planeta movido/rotado/escalado)
        let to_local = face_transform.affine().inverse();

        let targets: Vec<LodPoint> = viewers
            .iter()
            .filter_map(|&p| {
                face_lod_point(face, to_local.transform_point3(p), |uv| {
                    terrain
                        .face_height(face_entity, uv.as_dvec2())
                        .unwrap_or(0.0)
                })
            })
            .map(|(point, _)| point)
            .collect();

        commands.trigger(FaceLodTarget {
            entity: face_entity,
            targets,
        });
    }
}

/// DEBUG (tecla G): dibuja el punto de cada cara que está generando detalle,
/// con el color del nivel de zoom pedido. Va aparte para que el plugin no dependa de
/// los gizmos cuando el debug está apagado.
fn draw_lod_gizmos(
    marked: Query<&GlobalTransform, With<LodViewer>>,
    cameras: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    faces: Query<(Entity, &Face, &GlobalTransform)>,
    terrain: PlanetTerrain,
    mut gizmos: Gizmos,
) {
    let viewers = viewer_positions(&marked, &cameras);
    for (face_entity, face, face_transform) in &faces {
        let to_local = face_transform.affine().inverse();
        for &p in &viewers {
            let ground = |uv: Vec2| {
                terrain
                    .face_height(face_entity, uv.as_dvec2())
                    .unwrap_or(0.0)
            };
            let Some((point, surface)) = face_lod_point(face, to_local.transform_point3(p), ground)
            else {
                continue;
            };
            let world_surface = face_transform.transform_point(surface);
            let s = face.radius * 0.01;
            let color = Color::hsl((point.depth as f32 * 47.0) % 360.0, 1.0, 0.6);
            for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
                gizmos.line(world_surface - axis * s, world_surface + axis * s, color);
            }
            gizmos.line(face_transform.translation(), world_surface, color);
        }
    }
}

/// EJEMPLO de emisor alternativo: mueve un objetivo en círculo sobre la cara Front.
/// (Para usarlo, agregalo en vez de `emit_face_lod_targets`.)
#[allow(dead_code)]
pub fn demo_lod_target(time: Res<Time>, faces: Query<(Entity, &Face)>, mut commands: Commands) {
    use super::face::CubeFace;
    let t = time.elapsed_secs() * 0.2;
    let uv = Vec2::new(0.5 + 0.4 * t.cos(), 0.5 + 0.4 * t.sin());

    for (face_entity, face) in &faces {
        let targets = if face.orientation == CubeFace::Front {
            vec![LodPoint {
                uv,
                depth: face.lod.max_depth,
            }]
        } else {
            Vec::new()
        };
        commands.trigger(FaceLodTarget {
            entity: face_entity,
            targets,
        });
    }
}

/*
|------------------------------------------------------------------------------------------------------------------------|
|--------------------------------------------------------|PLUGIN|--------------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

/// Set del sistema de LOD, por si querés ordenar tus sistemas respecto de él.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub struct QscLodSet;

pub fn lod_plugin(app: &mut App) {
    // En Update (y no en PostUpdate) para que los tiles nuevos pasen por la propagación de
    // Transform/Visibility de ESTE frame: si no, aparecerían un frame tarde (parpadeo).
    app.init_resource::<QscDebug>().add_systems(
        Update,
        (
            emit_face_lod_targets.in_set(QscLodSet),
            draw_lod_gizmos.run_if(|debug: Res<QscDebug>| debug.gizmos),
        ),
    );
}
