/*
|------------------------------------------------------------------------------------------------------------------------|
|-------------------------------------------------------|VISOR|----------------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

//! Todo lo necesario para "ver" un planeta sin escribir nada más:
//! cámara orbital con zoom, luz y HUD con el nivel de zoom.
//! Cada cosa se crea SOLO si no existe ya (si tu juego tiene su cámara, se respeta).
//!
//! Controles de `PlanetCamera`:
//! * Rueda / W,S / +,-  : zoom (exponencial: cuanto más cerca, más fino)
//! * Arrastrar (click izq. o der.) / flechas : orbitar
//! * C : colores por nivel on/off      G : gizmos de LOD on/off

use bevy::{
    input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit},
    math::{DQuat, DVec3},
    prelude::*,
};

use super::{
    height_provider::PlanetTerrain,
    lod::{QscDebug, QscLodSet, target_depth},
    origin::FloatingOrigin,
    planet::{Planet, PlanetStats},
    tile::TileMaterials,
};

/// Qué crea el visor automáticamente cuando aparece el primer planeta.
#[derive(Resource, Clone, Copy, Debug)]
pub struct PlanetViewerSettings {
    /// Crea una `PlanetCamera` si no hay ninguna `Camera3d`.
    pub auto_camera: bool,
    /// Crea una luz direccional si no hay ninguna.
    pub auto_light: bool,
    /// Muestra el HUD con el nivel de zoom.
    pub hud: bool,
}

impl Default for PlanetViewerSettings {
    fn default() -> Self {
        Self {
            auto_camera: true,
            auto_light: true,
            hud: true,
        }
    }
}

/// Cámara que orbita un planeta. Se puede poner también en tu propia cámara.
/// Trae `FloatingOrigin`: la cámara se mantiene cerca de (0,0,0) y se mueve el mundo
/// (imprescindible para planetas grandes, ver `origin.rs`).
#[derive(Component, Clone, Debug)]
#[require(Camera3d, FloatingOrigin)]
pub struct PlanetCamera {
    /// Planeta a orbitar. `None` = el primero que encuentre.
    pub target: Option<Entity>,
    /// Altura sobre la superficie (sobre el TERRENO si el planeta tiene `HeightProvider`).
    /// `None` = se inicializa en 2 radios.
    pub altitude: Option<f32>,
    /// Ángulos de la órbita en f64: sobre la Tierra, un paso de f32 en el ángulo ya son ~0,4 m.
    pub yaw: f64,
    pub pitch: f64,
    /// Fracción de altura que se avanza por "línea" de rueda.
    pub zoom_speed: f32,
    /// Radianes por pixel arrastrado (a 1 radio de altura; más cerca gira más lento).
    pub rotate_speed: f32,
    /// Altura mínima (unidades del mundo). `None` = el tamaño del quad más chico del planeta.
    pub min_altitude: Option<f32>,
    /// Altura máxima, en fracciones del radio.
    pub max_altitude: f32,
    /// Seguir el relieve (`HeightProvider`): la altura se mide desde el terreno de abajo.
    pub follow_terrain: bool,
    /// Altura del terreno debajo de la cámara (unidades del mundo). Solo lectura.
    pub ground: f32,
}

impl Default for PlanetCamera {
    fn default() -> Self {
        Self {
            target: None,
            altitude: None,
            yaw: 0.6,
            pitch: -0.4,
            zoom_speed: 0.12,
            rotate_speed: 0.005,
            min_altitude: None,
            max_altitude: 20.0,
            follow_terrain: true,
            ground: 0.0,
        }
    }
}

impl PlanetCamera {
    pub fn new(target: Entity) -> Self {
        Self {
            target: Some(target),
            ..default()
        }
    }
}

#[derive(Component)]
struct PlanetHud;

/*
|------------------------------------------------------------------------------------------------------------------------|
|-------------------------------------------------------|SISTEMAS|-------------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

/// Cuando aparece el primer planeta, crea cámara/luz/HUD si hacen falta (una sola vez).
fn auto_spawn_viewer(
    settings: Res<PlanetViewerSettings>,
    planets: Query<Entity, With<Planet>>,
    cameras: Query<(), With<Camera3d>>,
    lights: Query<(), With<DirectionalLight>>,
    mut done: Local<bool>,
    mut commands: Commands,
) {
    if *done {
        return;
    }
    let Some(planet) = planets.iter().next() else {
        return;
    };
    *done = true;

    if settings.auto_camera && cameras.is_empty() {
        commands.spawn((Name::new("Planet Camera"), PlanetCamera::new(planet)));
    }

    if settings.auto_light && lights.is_empty() {
        commands.spawn((
            Name::new("Sun"),
            DirectionalLight {
                illuminance: 8_000.0,
                ..default()
            },
            Transform::from_xyz(1.0, 0.8, 0.6).looking_at(Vec3::ZERO, Vec3::Y),
        ));
    }

    if settings.hud {
        commands.spawn((
            Name::new("Planet HUD"),
            PlanetHud,
            Text::new(""),
            TextFont {
                font_size: FontSize::Px(15.0),
                ..default()
            },
            TextColor(Color::WHITE),
            Node {
                position_type: PositionType::Absolute,
                top: Val::Px(10.0),
                left: Val::Px(10.0),
                padding: UiRect::all(Val::Px(8.0)),
                ..default()
            },
            BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.55)),
        ));
    }
}

/// Radio en mundo (tiene en cuenta la escala del planeta).
fn world_radius(planet: &Planet, transform: &GlobalTransform) -> f32 {
    let (scale, _, _) = transform.to_scale_rotation_translation();
    planet.radius * scale.max_element()
}

/// Zoom + órbita.
fn planet_camera_control(
    mouse_buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    scroll: Res<AccumulatedMouseScroll>,
    motion: Res<AccumulatedMouseMotion>,
    time: Res<Time>,
    planets: Query<(Entity, &Planet, &Transform, &GlobalTransform), Without<PlanetCamera>>,
    terrain: PlanetTerrain,
    mut cameras: Query<
        (&mut PlanetCamera, &mut Transform, Option<&mut Projection>),
        Without<Planet>,
    >,
) {
    let dt = time.delta_secs();

    for (mut cam, mut transform, projection) in &mut cameras {
        // planeta objetivo (o el primero)
        let target = cam
            .target
            .filter(|e| planets.contains(*e))
            .or_else(|| planets.iter().next().map(|p| p.0));
        let Some(target) = target else {
            continue;
        };
        cam.target = Some(target);
        let Ok((_, planet, planet_tf, planet_gt)) = planets.get(target) else {
            continue;
        };
        let radius = world_radius(planet, planet_gt);
        // el centro es un f32 exacto; sumarle el offset en f64 y recién ahí redondear
        // deja a la cámara con precisión completa (está cerca del origen)
        let center = planet_tf.translation.as_dvec3();
        let min_alt = cam.min_altitude.unwrap_or_else(|| {
            planet.min_quad_size() * radius / planet.radius.max(f32::MIN_POSITIVE)
        });
        let max_alt = radius * cam.max_altitude;
        let mut altitude = cam.altitude.unwrap_or(radius * 2.0);

        // ---------------- zoom ----------------
        let mut lines = match scroll.unit {
            MouseScrollUnit::Line => scroll.delta.y,
            MouseScrollUnit::Pixel => scroll.delta.y / 40.0,
        };
        if keys.any_pressed([KeyCode::KeyW, KeyCode::Equal, KeyCode::NumpadAdd]) {
            lines += 8.0 * dt;
        }
        if keys.any_pressed([KeyCode::KeyS, KeyCode::Minus, KeyCode::NumpadSubtract]) {
            lines -= 8.0 * dt;
        }
        // exponencial: cada "línea" acerca un % de la altura actual
        altitude *= (1.0 - cam.zoom_speed).powf(lines);
        altitude = altitude.clamp(min_alt, max_alt.max(min_alt));

        // ---------------- órbita ----------------
        // cerca de la superficie se gira más lento (proporcional a la altura)
        let slow = (altitude as f64 / radius as f64).clamp(1e-12, 1.0);
        let mut delta = Vec2::ZERO;
        if mouse_buttons.any_pressed([MouseButton::Left, MouseButton::Right]) {
            delta += motion.delta * cam.rotate_speed;
        }
        let key_speed = 1.5 * dt;
        if keys.pressed(KeyCode::ArrowLeft) {
            delta.x -= key_speed;
        }
        if keys.pressed(KeyCode::ArrowRight) {
            delta.x += key_speed;
        }
        if keys.pressed(KeyCode::ArrowUp) {
            delta.y -= key_speed;
        }
        if keys.pressed(KeyCode::ArrowDown) {
            delta.y += key_speed;
        }
        cam.yaw -= delta.x as f64 * slow;
        cam.pitch = (cam.pitch - delta.y as f64 * slow).clamp(-1.55, 1.55);
        cam.altitude = Some(altitude);

        // ---------------- transform ----------------
        let rotation_d = DQuat::from_euler(EulerRot::YXZ, cam.yaw, cam.pitch, 0.0);

        // ---------------- terreno ----------------
        // altura del relieve debajo de la cámara: sube al instante (nunca queda enterrada)
        // y baja suave (los tiles se refinan y la altura cambia un poco)
        let scale = radius / planet.radius.max(f32::MIN_POSITIVE);
        let wanted = if cam.follow_terrain {
            let local_dir = planet_gt.rotation().inverse().as_dquat() * (rotation_d * DVec3::Z);
            terrain
                .height_at(target, local_dir)
                .map(|h| h * scale)
                .unwrap_or(cam.ground)
        } else {
            0.0
        };
        if wanted > cam.ground {
            cam.ground = wanted;
        } else {
            cam.ground += (wanted - cam.ground) * (1.0 - (-8.0 * dt).exp());
        }

        // vector planeta -> cámara, en f64
        let offset = rotation_d * DVec3::Z * (radius as f64 + cam.ground as f64 + altitude as f64);
        transform.rotation = rotation_d.as_quat(); // mira hacia -Z local => al centro

        transform.translation = (center + offset).as_vec3();

        // near/far acompañan al zoom para no recortar la superficie al acercarse
        if let Some(mut projection) = projection {
            if let Projection::Perspective(p) = projection.as_mut() {
                p.near = (altitude * 0.05).clamp(1e-5, 1.0);
                p.far = (radius + altitude) * 4.0;
            }
        }
    }
}

/// Teclas de depuración.
fn debug_keys(
    keys: Res<ButtonInput<KeyCode>>,
    mut debug: ResMut<QscDebug>,
    mut tile_materials: ResMut<TileMaterials>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    if keys.just_pressed(KeyCode::KeyG) {
        debug.gizmos = !debug.gizmos;
    }
    if keys.just_pressed(KeyCode::KeyC) {
        let on = !tile_materials.debug_colors;
        tile_materials.set_debug_colors(on, &mut materials);
    }
}

/// Texto del HUD: altura, zoom objetivo, zoom real y tiles.
fn update_hud(
    mut hud: Query<&mut Text, With<PlanetHud>>,
    cameras: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    planet_cameras: Query<&PlanetCamera>,
    planets: Query<(Entity, &Planet, &PlanetStats, &GlobalTransform)>,
    debug: Res<QscDebug>,
    tile_materials: Res<TileMaterials>,
) {
    let Ok(mut text) = hud.single_mut() else {
        return;
    };
    let camera_pos = cameras
        .iter()
        .find(|(c, _)| c.is_active)
        .map(|(_, t)| t.translation());

    let mut out = String::new();
    for (i, (entity, planet, stats, transform)) in planets.iter().enumerate() {
        let radius = world_radius(planet, transform);
        out.push_str(&format!(
            "Planeta {} (radio {})\n",
            i,
            fmt_dist(planet.radius)
        ));
        // la altura de la PlanetCamera es exacta; si no, se calcula (f32)
        let altitude = planet_cameras
            .iter()
            .find(|c| c.target == Some(entity))
            .and_then(|c| c.altitude)
            .or_else(|| {
                camera_pos.map(|cam| (cam.distance(transform.translation()) - radius).max(0.0))
            });
        if let Some(altitude) = altitude {
            // el LOD trabaja en espacio local: pasamos la altura a unidades locales
            let local_alt = altitude * planet.radius / radius;
            let wanted = target_depth(local_alt, planet.radius, &planet.lod);
            out.push_str(&format!("  Altura: {}\n", fmt_dist(altitude)));
            if let Some(ground) = planet_cameras
                .iter()
                .find(|c| c.target == Some(entity) && c.ground != 0.0)
                .map(|c| c.ground)
            {
                out.push_str(&format!("  Terreno: {}\n", fmt_dist(ground)));
            }
            out.push_str(&format!(
                "  Zoom objetivo: {wanted} / {}\n",
                planet.lod.max_depth
            ));
        }
        out.push_str(&format!("  Zoom actual (max): {}\n", stats.max_zoom));
        out.push_str(&format!(
            "  Quad mas chico: {}\n",
            fmt_dist(planet.min_quad_size())
        ));
        out.push_str(&format!("  Tiles: {}\n", stats.tiles));
        if stats.loading > 0 || stats.retiring > 0 {
            out.push_str(&format!(
                "  Cargando: {} (viejos visibles: {})\n",
                stats.loading, stats.retiring
            ));
        }
    }
    out.push_str(&format!(
        "\nRueda/W/S: zoom | Arrastrar/flechas: orbitar\nC: colores por nivel [{}] | G: gizmos [{}]",
        if tile_materials.debug_colors { "on" } else { "off" },
        if debug.gizmos { "on" } else { "off" },
    ));

    if text.0 != out {
        text.0 = out;
    }
}

/// 1234567.0 -> "1234.57 km", 12.3 -> "12.30 m" (asumiendo 1 unidad = 1 metro).
fn fmt_dist(d: f32) -> String {
    if d.abs() >= 10_000.0 {
        format!("{:.2} km", d / 1000.0)
    } else if d.abs() >= 1.0 {
        format!("{d:.2} m")
    } else {
        format!("{:.1} cm", d * 100.0)
    }
}

/*
|------------------------------------------------------------------------------------------------------------------------|
|--------------------------------------------------------|PLUGIN|--------------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

pub fn viewer_plugin(app: &mut App) {
    app.init_resource::<PlanetViewerSettings>().add_systems(
        Update,
        (
            auto_spawn_viewer,
            planet_camera_control.before(QscLodSet),
            debug_keys,
            update_hud,
        ),
    );
}
