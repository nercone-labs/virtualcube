//! Where the screen goes: in front of the head as it is when the viewer starts, upright.

use openxr::{Posef, Quaternionf, Vector3f};

/// Rotates `v` by the unit quaternion `q`.
pub fn rotate(q: Quaternionf, v: Vector3f) -> Vector3f {
    // v' = v + 2w(u × v) + 2u × (u × v), with u the vector part of q.
    let (ux, uy, uz, w) = (q.x, q.y, q.z, q.w);
    let cross = |a: [f32; 3], b: [f32; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
    let u = [ux, uy, uz];
    let vv = [v.x, v.y, v.z];
    let t = cross(u, vv);
    let t = [2.0 * t[0], 2.0 * t[1], 2.0 * t[2]];
    let c = cross(u, t);
    Vector3f { x: v.x + w * t[0] + c[0], y: v.y + w * t[1] + c[1], z: v.z + w * t[2] + c[2] }
}

/// The pose of a quad `distance` metres in front of `head`, `height_offset` metres above
/// eye level, facing the head. Only the head's yaw counts: a screen tilted with the head
/// at the moment it appeared would stay tilted.
pub fn quad_pose(head: Posef, distance: f32, height_offset: f32) -> Posef {
    // OpenXR looks down -Z.
    let forward = rotate(head.orientation, Vector3f { x: 0.0, y: 0.0, z: -1.0 });
    let flat = (forward.x * forward.x + forward.z * forward.z).sqrt();
    // Looking straight up or down: no yaw to keep, so face the space's own forward.
    let (fx, fz) = if flat < 1e-3 { (0.0, -1.0) } else { (forward.x / flat, forward.z / flat) };
    // The rotation about +Y that turns -Z into (fx, 0, fz).
    let yaw = (-fx).atan2(-fz);
    let (s, c) = (yaw / 2.0).sin_cos();
    Posef {
        orientation: Quaternionf { x: 0.0, y: s, z: 0.0, w: c },
        position: Vector3f { x: head.position.x + fx * distance, y: head.position.y + height_offset, z: head.position.z + fz * distance },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-4
    }

    fn yaw(deg: f32) -> Quaternionf {
        let (s, c) = (deg.to_radians() / 2.0).sin_cos();
        Quaternionf { x: 0.0, y: s, z: 0.0, w: c }
    }

    #[test]
    fn straight_ahead() {
        let head = Posef { orientation: Quaternionf::IDENTITY, position: Vector3f { x: 0.5, y: 1.7, z: 0.0 } };
        let p = quad_pose(head, 2.0, -0.1);
        assert!(close(p.position.x, 0.5) && close(p.position.y, 1.6) && close(p.position.z, -2.0));
        assert!(close(p.orientation.y, 0.0) && close(p.orientation.w, 1.0));
    }

    #[test]
    fn turned_left_and_pitched() {
        // Turned 90° to the left (counter-clockwise about +Y): forward is -X.
        let head = Posef { orientation: yaw(90.0), position: Vector3f::default() };
        let p = quad_pose(head, 1.0, 0.0);
        assert!(close(p.position.x, -1.0) && close(p.position.z, 0.0), "{:?}", p.position);
        // The quad's normal (+Z) points back at the head.
        let normal = rotate(p.orientation, Vector3f { x: 0.0, y: 0.0, z: 1.0 });
        assert!(close(normal.x, 1.0) && close(normal.z, 0.0));

        // Pitched down 30° as well: the screen still sits at eye level, upright.
        let (s, c) = (-15f32.to_radians().sin(), 15f32.to_radians().cos());
        let pitch = Quaternionf { x: s, y: 0.0, z: 0.0, w: c };
        let q = yaw(90.0);
        // q * pitch
        let combined = Quaternionf {
            w: q.w * pitch.w - q.x * pitch.x - q.y * pitch.y - q.z * pitch.z,
            x: q.w * pitch.x + q.x * pitch.w + q.y * pitch.z - q.z * pitch.y,
            y: q.w * pitch.y - q.x * pitch.z + q.y * pitch.w + q.z * pitch.x,
            z: q.w * pitch.z + q.x * pitch.y - q.y * pitch.x + q.z * pitch.w,
        };
        let p = quad_pose(Posef { orientation: combined, position: Vector3f::default() }, 1.0, 0.0);
        assert!(close(p.position.x, -1.0) && close(p.position.y, 0.0) && close(p.position.z, 0.0), "{:?}", p.position);
        assert!(close(p.orientation.x, 0.0) && close(p.orientation.z, 0.0));
    }

    #[test]
    fn looking_straight_down() {
        let (s, c) = (-45f32.to_radians().sin(), 45f32.to_radians().cos());
        let head = Posef { orientation: Quaternionf { x: s, y: 0.0, z: 0.0, w: c }, position: Vector3f::default() };
        let p = quad_pose(head, 1.0, 0.0);
        assert!(close(p.position.z, -1.0));
    }
}
