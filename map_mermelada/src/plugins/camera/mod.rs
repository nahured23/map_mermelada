
pub mod fly_camera;
pub mod camera_control;

use bevy::prelude::*;

use fly_camera::fly_camera_plugin;

pub fn camera_plugin(app:&mut App){
    app
    .add_plugins(fly_camera_plugin);
}