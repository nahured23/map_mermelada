use bevy::{
        prelude::*, 
        window::{
            WindowResolution,
            PresentMode,
            PrimaryWindow,
            WindowMode,
        }
    };

/*
|------------------------------------------------------------------------------------------------------------------------|
|----------------------------------------------|CONFIGURACIONES CONSTANTES|----------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/



const TITLE_SET:&str = "MERMELADA";


pub fn settings_app(app:&mut App){
    app.add_plugins(
        DefaultPlugins.set(windows_config_selector(WindowSelector::Defauld))
    )
    .add_systems(Startup,maximize_on_start);
}




/*
|------------------------------------------------------------------------------------------------------------------------|
|-----------------------------------------------|CONFIGURACION DE VENTANA|-----------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/

enum WindowSelector{
    Defauld,
    WindowsMode,
}

fn windows_config_selector(select:WindowSelector)->WindowPlugin{
    match select {
        WindowSelector::Defauld => windows_config_base(),
        WindowSelector::WindowsMode => windows_config_windows_mode(),
    }
    
}


fn windows_config_base()->WindowPlugin{
    WindowPlugin{
        ..Default::default()
    }
}

fn windows_config_windows_mode()->WindowPlugin{
    WindowPlugin {
        primary_window: Some(Window {
            title: TITLE_SET.into(),
            mode:WindowMode::Windowed,
            present_mode: PresentMode::AutoVsync,
            resizable: true,
            ..default()
        }),
        ..default()
    }
}


/*
|------------------------------------------------------------------------------------------------------------------------|
|-----------------------------------------------------|HERRAMIENTAS|-----------------------------------------------------|
|------------------------------------------------------------------------------------------------------------------------|
*/


fn maximize_on_start(
    mut window_query: Query<&mut Window, With<PrimaryWindow>>,
) {
    if let Ok(mut window) = window_query.single_mut() {
        window.set_maximized(true);
    }
}

