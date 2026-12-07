pub mod app;
pub mod interfaz;
pub mod engine;
pub mod camera;
pub mod debug;
pub mod utils;

use bevy::prelude::*;

use app::app_plugin ; // SIEMPRE TIENE QUE ESTAR PRIMERO YA QUE ES LA CONFIGURACION
use interfaz::plugin_ui;
use engine::engine_plugin;
use camera::camera_plugin;
use debug::debug_plugin;

pub fn plugins_settings(app:&mut App){
    app
    .add_plugins(primary_load)
    .add_plugins(secundary_load);
}

// Para tener un orden a la hora de cargar los plugins se va a martener en primario y secundario
pub fn primary_load(app:&mut App){
    app
    .add_plugins(app_plugin);
}

pub fn secundary_load(app:&mut App){
    app
    .add_plugins(plugin_ui)
    .add_plugins(engine_plugin)
    .add_plugins(camera_plugin)
    .add_plugins(debug_plugin);
}