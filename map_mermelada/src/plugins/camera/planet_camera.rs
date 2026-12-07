use bevy::{
    input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll, MouseScrollUnit},
    prelude::*,
};

const EPSILON_SQ: f32 = 1.0e-10;

/// Controlador de mapa para una cámara 3D sobre un planeta esférico.
///
/// Arrastrar con el botón izquierdo panea sobre la esfera y la rueda acerca/aleja
/// alrededor del punto enfocado. El controlador escribe la Transform de la cámara:
/// no lo combines con FreeCameraPlugin ni con otro controlador de rotación/movimiento.
#[derive(Component, Debug)]
pub struct PlanetMapCamera {
    /// Centro del planeta en coordenadas del mundo.
    pub planet_center: Vec3,
    /// Radio del planeta, en las mismas unidades que Transform.
    pub planet_radius: f32,
    /// Eje que define el norte global del planeta. Por defecto, +Y.
    pub north_axis: Vec3,
    /// Altura mínima de la cámara sobre la superficie.
    pub min_height: f32,
    /// Altura máxima de la cámara sobre la superficie.
    pub max_height: f32,
    /// Radianes de paneo por píxel de arrastre.
    pub pan_sensitivity: f32,
    /// Intensidad exponencial del zoom por unidad de rueda.
    pub zoom_sensitivity: f32,

    // Estado interno del mapa.
    focus_direction: Vec3,
    tangent_north: Vec3,
    height: f32,
    initialized: bool,
}

impl PlanetMapCamera {
    pub fn new(planet_center: Vec3, planet_radius: f32) -> Self {
        let radius = planet_radius.max(1.0);

        Self {
            planet_center,
            planet_radius: radius,
            north_axis: Vec3::Y,
            min_height: (radius * 0.00005).max(10.0),
            max_height: radius * 12.0,
            pan_sensitivity: 0.002,
            zoom_sensitivity: 0.15,
            focus_direction: Vec3::X,
            tangent_north: Vec3::Y,
            height: radius,
            initialized: false,
        }
    }

    fn initialize_from_transform(&mut self, transform: &Transform) {
        if self.initialized {
            return;
        }

        let offset = transform.translation - self.planet_center;
        let distance_from_center = offset.length();

        self.focus_direction = if distance_from_center > 1.0e-5 {
            offset / distance_from_center
        } else {
            Vec3::X
        };

        self.height = if distance_from_center > 1.0e-5 {
            distance_from_center - self.planet_radius
        } else {
            self.planet_radius
        };
        self.height = self.clamped_height();

        self.north_axis = self.north_axis.normalize_or_zero();
        if self.north_axis.length_squared() < EPSILON_SQ {
            self.north_axis = Vec3::Y;
        }

        self.tangent_north = tangent_from_axis(self.focus_direction, self.north_axis);
        self.initialized = true;
    }

    /// Aplica el arrastre del mouse. delta.x/y están expresados en píxeles.
    fn pan(&mut self, delta: Vec2) {
        let yaw = Quat::from_axis_angle(
            self.north_axis,
            delta.x * self.pan_sensitivity,
        );
        self.rotate_focus_frame(yaw);

        // El eje este local permanece tangente incluso cerca de los polos.
        let east = self
            .focus_direction
            .cross(self.tangent_north)
            .normalize_or_zero();

        if east.length_squared() > EPSILON_SQ {
            let pitch = Quat::from_axis_angle(
                east,
                delta.y * self.pan_sensitivity,
            );
            self.rotate_focus_frame(pitch);
        }
    }

    fn rotate_focus_frame(&mut self, rotation: Quat) {
        self.focus_direction = (rotation * self.focus_direction).normalize_or_zero();

        let rotated_north = rotation * self.tangent_north;
        let north_on_tangent = rotated_north
            - self.focus_direction * rotated_north.dot(self.focus_direction);

        self.tangent_north = north_on_tangent.normalize_or_zero();
        if self.tangent_north.length_squared() < EPSILON_SQ {
            self.tangent_north = tangent_from_axis(self.focus_direction, self.north_axis);
        }
    }

    fn zoom(&mut self, scroll: f32) {
        // Scroll positivo acerca; scroll negativo aleja.
        self.height *= (-scroll * self.zoom_sensitivity).exp();
        self.height = self.clamped_height();
    }

    fn clamped_height(&self) -> f32 {
        let min = self.min_height.max(1.0);
        let max = self.max_height.max(min);
        self.height.clamp(min, max)
    }

    fn apply_to_transform(&self, transform: &mut Transform) {
        let direction = self.focus_direction.normalize_or_zero();
        if direction.length_squared() < EPSILON_SQ {
            return;
        }

        let target = self.planet_center + direction * self.planet_radius;
        let camera_position =
            self.planet_center + direction * (self.planet_radius + self.height);

        let up_on_tangent = self.tangent_north
            - direction * self.tangent_north.dot(direction);
        let camera_up = if up_on_tangent.length_squared() > EPSILON_SQ {
            up_on_tangent.normalize()
        } else {
            tangent_from_axis(direction, self.north_axis)
        };

        transform.translation = camera_position;
        transform.look_at(target, camera_up);
    }
}

fn tangent_from_axis(direction: Vec3, preferred_axis: Vec3) -> Vec3 {
    let mut tangent = preferred_axis - direction * preferred_axis.dot(direction);

    // Si el eje preferido apunta casi en la misma dirección que el radio,
    // elegimos otro eje para evitar un vector degenerado en los polos.
    if tangent.length_squared() < EPSILON_SQ {
        let fallback = if direction.dot(Vec3::X).abs() < 0.9 {
            Vec3::X
        } else {
            Vec3::Z
        };
        tangent = fallback - direction * fallback.dot(direction);
    }

    tangent.normalize_or_zero()
}

fn planet_map_camera_controls(
    mouse_buttons: Res<ButtonInput<MouseButton>>,
    mouse_motion: Res<AccumulatedMouseMotion>,
    mouse_scroll: Res<AccumulatedMouseScroll>,
    mut cameras: Query<(&mut Transform, &mut PlanetMapCamera)>,
) {
    let drag_delta = if mouse_buttons.pressed(MouseButton::Left) {
        mouse_motion.delta
    } else {
        Vec2::ZERO
    };

    let scroll_amount = match mouse_scroll.unit {
        MouseScrollUnit::Line => mouse_scroll.delta.y,
        MouseScrollUnit::Pixel => mouse_scroll.delta.y / 16.0,
    };

    for (mut transform, mut controller) in &mut cameras {
        controller.initialize_from_transform(&transform);

        if drag_delta.length_squared() > 0.0 {
            controller.pan(drag_delta);
        }

        if scroll_amount.abs() > 0.0 {
            controller.zoom(scroll_amount);
        }

        controller.apply_to_transform(&mut transform);
    }
}

/// Registra el controlador en Update.
///
/// Llamar una sola vez desde el armado de la App. La cámara necesita el componente
/// `PlanetMapCamera`; este sistema no crea cámaras nuevas.
pub fn planet_map_camera_plugin(app: &mut App) {
    app.add_systems(Update, planet_map_camera_controls);
}
