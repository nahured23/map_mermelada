
pub mod fly_camera;
pub mod camera_control;
pub mod planet_camera;

use bevy::prelude::*;

use fly_camera::fly_camera_plugin;
use camera_control::{control_plugin,Camera};
use planet_camera::{planet_map_camera_plugin,PlanetMapCamera};

fn setugp(mut commands: Commands) {
    let radius = 6_378_937.0;
    let start_height = 50_000_000.0;

    commands.spawn((
        Camera3d::default(),
        Transform::from_xyz(radius + start_height, 0.0, 0.0),
        Projection::Perspective(PerspectiveProjection {
            far: 100_000_000.0,
            ..default()
        }),
        Camera, // Conservá este marcador si lo usan otros sistemas.
        PlanetMapCamera::new(Vec3::ZERO, radius),
    ));
}



pub fn camera_plugin(app:&mut App){
    app
    //.add_systems(Startup,setup)
    .add_plugins(planet_map_camera_plugin)
    .add_plugins(control_plugin);
    //.add_plugins(fly_camera_plugin);
}