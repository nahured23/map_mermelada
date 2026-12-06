mod base_app;

use bevy::prelude::*;

use base_app::settings_app;

pub fn app_plugin(app:&mut App){
    app.add_plugins(settings_app);
}