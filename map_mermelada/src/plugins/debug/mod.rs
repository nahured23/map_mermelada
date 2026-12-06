mod grid_bround;

use bevy::prelude::*;

use grid_bround::grid_ground_debug;

pub fn debug_plugin(app:&mut App){
    app
    .add_plugins(grid_ground_debug);
}