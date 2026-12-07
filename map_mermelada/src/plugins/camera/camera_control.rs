use bevy::prelude::*;


#[derive(Component)]
pub struct Camera;


#[derive(Component, Debug, Clone, Copy)]
pub struct GravityOrientation {
    /// Centro del planeta en coordenadas del mundo.
    pub center: Vec3,
    /// Arriba radial: desde el centro hacia la entidad.
    pub up: Vec3,
}

impl GravityOrientation {
    pub fn new(center: Vec3) -> Self {
        Self {
            center,
            // Valor inicial; se actualiza en cuanto la entidad esté fuera del centro.
            up: Vec3::Y,
        }
    }

    pub fn down(&self) -> Vec3 {
        -self.up
    }
}

/// Marca un nodo raíz/pivote cuyo eje local +Y debe apuntar hacia arriba radial.
/// No la pongas en la cámara si esa misma Transform contiene el pitch de la freecam.
#[derive(Component)]
pub struct GravityFrame;

#[derive(SystemSet, Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct GravityOrientationSet;

pub struct PlanetGravityPlugin;

impl Plugin for PlanetGravityPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(
            Update,
            (update_gravity_orientation, align_gravity_frame)
                .chain()
                .in_set(GravityOrientationSet),
        );
    }
}

fn update_gravity_orientation(
    mut query: Query<(&Transform, &mut GravityOrientation)>,
) {
    for (transform, mut gravity) in &mut query {
        // Funciona también si el centro del planeta no está en Vec3::ZERO.
        let radial = transform.translation - gravity.center;

        // En el centro no hay una dirección radial definida; conservamos el último up válido.
        if radial.length_squared() > 1e-12 {
            gravity.up = radial.normalize();
        }
    }
}

fn align_gravity_frame(
    mut query: Query<(&mut Transform, &GravityOrientation), With<GravityFrame>>,
) {
    for (mut transform, gravity) in &mut query {
        let target_up = gravity.up.normalize_or_zero();
        let current_up = (transform.rotation * Vec3::Y).normalize_or_zero();

        if target_up.length_squared() < 1e-12 || current_up.length_squared() < 1e-12 {
            continue;
        }

        let align = Quat::from_rotation_arc(current_up, target_up);
        transform.rotation = (align * transform.rotation).normalize();
    }
}

pub fn control_plugin(app:&mut App){
    app;
    //.add_systems(Update,update_gravity_orientation);
    //.add_systems(Update, align_gravity_frame);
}