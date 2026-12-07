/*
|------------------------------------------------------------------------------------------------------------------------|
|---------------------------------------------------|ORIGEN FLOTANTE|----------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

//! Por qué hace falta: Bevy (y la GPU) trabajan en f32. Un f32 a 6.378 km del origen solo
//! tiene ~0,5 m de precisión, así que si la cámara está en la superficie de la Tierra en
//! coordenadas absolutas, cada vértice "salta" hasta medio metro => la malla se ve
//! deformada, como con ruido de colinas.
//!
//! Solución: la cámara se mantiene SIEMPRE cerca de (0,0,0). Cuando se aleja más de
//! `threshold`, se corre TODO el mundo (todas las entidades raíz con `Transform`) para
//! que vuelva al origen. Las posiciones relativas no cambian, pero ahora lo que está
//! cerca de la cámara tiene números chicos => precisión de sobra.
//!
//! El corrimiento se redondea a un múltiplo de la precisión del f32 de los objetos
//! (p. ej. 0,5 m para la Tierra), así la resta es EXACTA y no hay saltos.
//!
//! Uso: no hace falta nada. Si no hay ninguna entidad con `FloatingOrigin`, se le pone
//! sola a la primera cámara 3D activa (`FloatingOriginSettings::auto_attach`).
//! `PlanetCamera` ya la trae.
//!
//! IMPORTANTE para tu código: las posiciones del mundo se mueven. Si guardás posiciones
//! absolutas en algún lado, sumales `FloatingOriginOffset` (en f64) para tener la real:
//! `posición_real = transform.translation.as_dvec3() + offset.0`.

use bevy::{math::DVec3, prelude::*};

/// La entidad que define el origen (normalmente la cámara). Tiene que ser raíz (sin padre).
#[derive(Component, Default, Clone, Copy, Debug)]
pub struct FloatingOrigin;

#[derive(Resource, Clone, Copy, Debug)]
pub struct FloatingOriginSettings {
    /// Activado/desactivado.
    pub enabled: bool,
    /// Si no hay `FloatingOrigin`, usar la primera cámara 3D activa.
    pub auto_attach: bool,
    /// Distancia al origen (en cualquier eje) a partir de la cual se recentra el mundo.
    pub threshold: f32,
}

impl Default for FloatingOriginSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            auto_attach: true,
            threshold: 500.0,
        }
    }
}

/// Cuánto se corrió el mundo en total (f64). `real = render + offset`.
#[derive(Resource, Clone, Copy, Debug, Default, PartialEq)]
pub struct FloatingOriginOffset(pub DVec3);

/*
|------------------------------------------------------------------------------------------------------------------------|
|-------------------------------------------------------|SISTEMAS|-------------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

/// Si no hay ningún `FloatingOrigin`, se lo pone a la primera cámara 3D activa sin padre.
fn auto_attach_origin(
    settings: Res<FloatingOriginSettings>,
    origins: Query<(), With<FloatingOrigin>>,
    cameras: Query<(Entity, &Camera), (With<Camera3d>, Without<ChildOf>)>,
    mut commands: Commands,
) {
    if !settings.enabled || !settings.auto_attach || !origins.is_empty() {
        return;
    }
    if let Some((entity, _)) = cameras.iter().find(|(_, c)| c.is_active) {
        commands.entity(entity).insert(FloatingOrigin);
    }
}

/// Distancia entre un f32 y el siguiente representable (para |x| = `magnitude`).
fn f32_ulp(magnitude: f32) -> f32 {
    if magnitude <= f32::MIN_POSITIVE {
        return f32::MIN_POSITIVE;
    }
    let exp = magnitude.log2().floor() as i32;
    2f32.powi(exp - 23)
}

/// Recentra el mundo cuando el origen se aleja demasiado.
/// Corre en PostUpdate, después de que los controladores movieron la cámara y antes de
/// propagar los Transform => en pantalla nunca se ve una posición sin recentrar.
fn recenter_world(
    settings: Res<FloatingOriginSettings>,
    mut offset: ResMut<FloatingOriginOffset>,
    origins: Query<Entity, (With<FloatingOrigin>, Without<ChildOf>)>,
    mut roots: Query<(Entity, &mut Transform), (Without<ChildOf>, Without<Node>)>,
) {
    if !settings.enabled {
        return;
    }
    let Some(origin) = origins.iter().next() else {
        return;
    };
    let Ok((_, origin_tf)) = roots.get(origin) else {
        return;
    };
    let camera = origin_tf.translation;
    if camera.abs().max_element() < settings.threshold {
        return;
    }

    // múltiplo de la precisión del objeto más lejano => todas las restas son exactas
    let quantum = roots
        .iter()
        .map(|(_, tf)| f32_ulp(tf.translation.abs().max_element()))
        .fold(1.0 / 1024.0, f32::max);
    let shift = (camera / quantum).round() * quantum;
    if shift == Vec3::ZERO {
        return;
    }

    for (_, mut tf) in &mut roots {
        tf.translation -= shift;
    }
    offset.0 += shift.as_dvec3();
}

/*
|------------------------------------------------------------------------------------------------------------------------|
|--------------------------------------------------------|PLUGIN|--------------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

pub fn origin_plugin(app: &mut App) {
    app.init_resource::<FloatingOriginSettings>()
        .init_resource::<FloatingOriginOffset>()
        .add_systems(
            PostUpdate,
            (auto_attach_origin, recenter_world)
                .chain()
                .before(TransformSystems::Propagate),
        );
}
