mod plugins;

use bevy::prelude::*;

use plugins::plugins_settings;// SIEMPRE TIENE QUE ESTAR PRIMERO YA QUE CONTIENE LA CONFIGURACION DE APP


/*
|------------------------------------------------------------------------------------------------------------------------|
|--------------------------------------------------|CUERPO DEL MAIN|-----------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/
fn main() {
    App::new().add_plugins(plugins_settings).run();
}


//cargo run --features bevy/dynamic_linking