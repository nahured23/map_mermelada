use bevy::{
    asset::RenderAssetUsages,
    mesh::{Indices, PrimitiveTopology},
    prelude::*,
};

pub fn grid_ground_debug(app: &mut App) {
    app;
      //.add_systems(Startup, spawn_debug_grid)
      //.add_systems(Update, draw_debug_axes_gizmos);
}

/// 1. Responsabilidad única (Startup): Crea la malla sólida y transparente del grid en el suelo.
pub fn spawn_debug_grid(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    let half_size = 20.0;
    let spacing = 1.0;
    let line_thickness = 0.03;

    let mut positions = Vec::new();
    let mut normals = Vec::new();
    let mut indices = Vec::new();

    let mut add_quad = |min_x: f32, max_x: f32, min_z: f32, max_z: f32| {
        let base_idx = positions.len() as u32;
        let y = 0.001;

        positions.extend_from_slice(&[
            [min_x, y, min_z],
            [min_x, y, max_z],
            [max_x, y, max_z],
            [max_x, y, min_z],
        ]);
        normals.extend_from_slice(&[[0.0, 1.0, 0.0]; 4]);
        indices.extend_from_slice(&[
            base_idx, base_idx + 1, base_idx + 2,
            base_idx, base_idx + 2, base_idx + 3,
        ]);
    };

    let steps = (half_size / spacing) as i32;
    let half_thick = line_thickness * 0.5;

    for i in -steps..=steps {
        let pos = i as f32 * spacing;
        add_quad(pos - half_thick, pos + half_thick, -half_size, half_size);
        add_quad(-half_size, half_size, pos - half_thick, pos + half_thick);
    }

    let mut mesh = Mesh::new(
        PrimitiveTopology::TriangleList,
        RenderAssetUsages::MAIN_WORLD | RenderAssetUsages::RENDER_WORLD,
    );
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, positions);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, normals);
    mesh.insert_indices(Indices::U32(indices));

    let material = materials.add(StandardMaterial {
        base_color: Color::srgba(1.0, 1.0, 1.0, 0.2),
        alpha_mode: AlphaMode::Blend,
        unlit: true,
        ..default()
    });

    commands.spawn((
        Name::new("DebugGroundGrid"),
        Mesh3d(meshes.add(mesh)),
        MeshMaterial3d(material),
        Transform::default(),
    ));
}

/// 2. Responsabilidad única (Update): Dibuja los ejes de referencia "infinitos" y el punto central.
pub fn draw_debug_axes_gizmos(mut gizmos: Gizmos) {
    let infinity = 10_000.0; // Distancia lo suficientemente grande para cruzar el frustum de la cámara
    let y_offset = 0.002;    // Apenas por encima del grid (0.001) para evitar parpadeos (z-fighting)

    // Eje X (Rojo) - Horizontal
    gizmos.line(
        Vec3::new(-infinity, y_offset, 0.0),
        Vec3::new(infinity, y_offset, 0.0),
        Color::srgba(0.95, 0.2, 0.2, 0.85),
    );

    // Eje Y (Verde) - Vertical
    gizmos.line(
        Vec3::new(0.0, -infinity, 0.0),
        Vec3::new(0.0, infinity, 0.0),
        Color::srgba(0.2, 0.95, 0.2, 0.85),
    );

    // Eje Z (Azul) - Profundidad
    gizmos.line(
        Vec3::new(0.0, y_offset, -infinity),
        Vec3::new(0.0, y_offset, infinity),
        Color::srgba(0.2, 0.5, 0.95, 0.85),
    );

    // Punto central en el origen (0, 0, 0)
    gizmos.sphere(Isometry3d::from_xyz(0.0, y_offset, 0.0), 0.12, Color::WHITE);
}