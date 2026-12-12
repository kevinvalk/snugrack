use super::*;

#[test]
fn front_and_top_end_up_at_pos_z_and_pos_y() {
    use Direction::*;
    for front in [PosX, NegX, PosY, NegY, PosZ, NegZ] {
        for up in [PosX, NegX, PosY, NegY, PosZ, NegZ].into_iter().filter(|u| u.vector().dot(front.vector()) == 0.0) {
            // A corner with one arm along the front and one along the top.
            let [f, u] = [front.vector() * 0.1, up.vector() * 0.05];
            let positions = [0.0, 0.0, 0.0, u.x, u.y, u.z, f.x, f.y, f.z].map(|v| v as f32);
            let (tris, _) = normalize(&positions, &Orientation { front, up, scale: 1.0 });
            let t = tris[0];
            // Inputs are f32, so allow for its precision.
            assert!(t[2].z.abs() < 1e-4 && (t[0].z + 100.0).abs() < 1e-4, "{front:?} {up:?}: {t:?}");
            assert!((t[1].y - 50.0).abs() < 1e-4 && t[0].y.abs() < 1e-4, "{front:?} {up:?}: {t:?}");
        }
    }
}
