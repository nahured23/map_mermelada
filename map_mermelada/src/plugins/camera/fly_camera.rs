use bevy::{
    camera_controller::free_camera::{FreeCamera, FreeCameraPlugin},
    prelude::*,
};

use crate::plugins::camera::camera_control::Camera;

pub fn fly_camera_plugin(app:&mut App){
    app
    .add_plugins( FreeCameraPlugin)
    .add_systems(Startup,setup);
}


fn setup(mut commands: Commands) {
    // Cámara voladora libre
    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(0.0, 2.0, 5.0).looking_at(Vec3::ZERO, Vec3::Y),
        FreeCamera::default(),
        Camera,
    ));
}