// Timing follows docs/animations/male-high-jump-smash.gif. Frames 0–125 last
// 20 ms each. Frame 126 holds for 270 ms, making a complete loop 2.79 seconds.
pub const SECONDS: f32 = 2.79;
pub const START_Z: f32 = 3.85;
pub const CONTACT: f32 = 71.0;
pub const END: f32 = 139.5;

type Key<const N: usize> = (f32, [f32; N]);

// Shape-preserving cubic interpolation. Zero slope at reversals prevents the
// feet dipping through the floor and the wrist overshooting the quick strike.
fn track<const N: usize>(keys: &[Key<N>], frame: f32) -> [f32; N] {
    let right = keys.partition_point(|(f, _)| *f <= frame);
    if right == 0 {
        return keys[0].1;
    }
    if right == keys.len() {
        return keys[right - 1].1;
    }
    let left = right - 1;
    let span = keys[right].0 - keys[left].0;
    let t = (frame - keys[left].0) / span;
    std::array::from_fn(|axis| {
        let slope =
            |i: usize| (keys[i + 1].1[axis] - keys[i].1[axis]) / (keys[i + 1].0 - keys[i].0);
        let tangent = |i: usize| {
            if i == 0 || i + 1 == keys.len() {
                return 0.0;
            }
            let a = slope(i - 1);
            let b = slope(i);
            if a * b <= 0.0 {
                0.0
            } else {
                2.0 * a * b / (a + b)
            }
        };
        let delta = keys[right].1[axis] - keys[left].1[axis];
        keys[left].1[axis]
            + t * t * (3.0 - 2.0 * t) * delta
            + span * t * (1.0 - t) * ((1.0 - t) * tangent(left) - t * tangent(right))
    })
}

// World-space pelvis depth, vertical displacement, forward lean and torso turn.
// The two recovery steps return the athlete to the opening mark for a continuous loop.
const BODY: &[Key<4>] = &[
    (0., [3.85, 0., 3., -12.]),
    (3., [3.88, -0.09, 9., -22.]),
    (7., [4.12, 0.055, 0., -34.]),
    (12., [4.58, 0.17, -3., -43.]),
    (18., [5.03, 0.025, -2., -50.]),
    (22., [5.11, -0.095, 4., -54.]),
    (25., [5.13, -0.115, 5., -58.]),
    (30., [5.45, 0.12, -1., -66.]),
    (35., [5.97, 0.195, -5., -74.]),
    (42., [6.31, 0.025, -6., -81.]),
    (47., [6.38, -0.13, -8., -87.]),
    (50., [6.38, -0.27, -12., -89.]),
    (54., [6.43, 0.015, -9., -92.]),
    (59., [6.44, 0.52, -12., -94.]),
    (65., [6.43, 0.88, -14., -93.]),
    (68., [6.42, 0.97, -9., -89.]),
    (71., [6.41, 0.99, 9., -77.]),
    (75., [6.4, 0.92, 21., -46.]),
    (83., [6.39, 0.47, 24., 12.]),
    (89., [6.38, -0.06, 21., 34.]),
    (93., [6.35, -0.24, 16., 37.]),
    (99., [6.08, -0.11, 10., 29.]),
    (110., [5.2, -0.055, 6., 8.]),
    (122., [4.09, -0.02, 4., -9.]),
    (126., [3.85, 0., 3., -12.]),
];

// Upper-arm, forearm and racket angles are absolute sagittal-plane angles
// measured from upright. Negative angles place the racket behind the athlete.
const STROKE: &[Key<4>] = &[
    (0., [141., 59., 38., 48.]),
    (12., [138., 20., 21., 40.]),
    (25., [166., -10., -2., 38.]),
    (42., [195., -15., -20., 42.]),
    (50., [216., -14., -24., 42.]),
    (55., [245., -37., -66., 58.]),
    (59., [259., -38., -93., 68.]),
    (64., [275., -30., -110., 70.]),
    (66., [300., -36., -112., 69.]),
    (68., [329., -15., -75., 66.]),
    (69., [346., 0., -43., 50.]),
    (70., [362., 13., -6., 26.]),
    (71., [374., 28., 32., 3.]),
    (72., [398., 52., 61., -16.]),
    (73., [414., 72., 86., -29.]),
    (76., [438., 108., 132., -51.]),
    (83., [461., 131., 153., -61.]),
    (90., [477., 125., 158., -55.]),
    (97., [481., 107., 124., -31.]),
    (105., [493., 81., 83., 6.]),
    (116., [499., 64., 48., 47.]),
    (126., [501., 59., 38., 48.]),
];

// Each foot stays planted between steps. End positions are in court space so
// a weight transfer cannot drag the grounded shoe along with the pelvis.
fn footstep(frame: f32, initial: f32, steps: &[(f32, f32, f32)], lift: f32) -> (f32, f32) {
    let mut z = initial;
    for &(start, end, dest) in steps {
        if frame < start {
            break;
        }
        if frame < end {
            let t = (frame - start) / (end - start);
            let ease = t * t * (3.0 - 2.0 * t);
            return (
                z + (dest - z) * ease,
                lift * (std::f32::consts::PI * t).sin().powi(2),
            );
        }
        z = dest;
    }
    (z, 0.0)
}

fn feet(frame: f32) -> [[f32; 3]; 2] {
    let (right, left) = if frame < 54.0 {
        // Two long bounds. The racket-side foot reaches the rear court first.
        (
            footstep(frame, 4.03, &[(2., 18., 5.39), (24., 42., 6.65)], 0.245),
            footstep(frame, 3.66, &[(6., 22., 4.87), (28., 47., 6.16)], 0.215),
        )
    } else if frame <= 93.0 {
        // Right stays behind through contact, then scissors forward in flight.
        let [rz, lz, ry, ly] = track(
            &[
                (54., [6.65, 6.16, 0., 0.]),
                (60., [6.72, 6.17, 0.75, 0.64]),
                (69., [6.79, 6.10, 1.15, 1.07]),
                (71., [6.76, 6.12, 1.18, 1.07]),
                (76., [6.52, 6.29, 1.10, 0.98]),
                (84., [6.19, 6.60, 0.53, 0.40]),
                (89., [6.14, 6.61, 0.09, 0.]),
                (93., [6.14, 6.61, 0., 0.]),
            ],
            frame,
        );
        ((rz, ry), (lz, ly))
    } else {
        (
            footstep(frame, 6.14, &[(95., 107., 5.42), (111., 124., 4.03)], 0.185),
            footstep(
                frame,
                6.61,
                &[(93., 103., 5.62), (103., 115., 4.56), (116., 126., 3.66)],
                0.185,
            ),
        )
    };
    [
        [-0.52, 0.10 + left.1, left.0],
        [-0.18, 0.10 + right.1, right.0],
    ]
}

// Transverse-plane rotation is handed off from the hips to the upper arm,
// forearm and racket. The racket stays cocked until after the elbow leads.
const ROTATION: &[Key<4>] = &[
    (0., [-6., -5., -9., -10.]),
    (42., [-47., 18., 26., 27.]),
    (58., [-58., 28., 34., 36.]),
    (64., [-54., 24., 34., 38.]),
    (67., [-47., 9., 24., 32.]),
    (69., [-39., -7., 9., 24.]),
    (71., [-31., -18., -9., 2.]),
    (74., [-14., -32., -26., -29.]),
    (82., [10., -41., -52., -59.]),
    (94., [23., -36., -46., -50.]),
    (110., [4., -16., -23., -20.]),
    (126., [-6., -5., -9., -10.]),
];

const GUIDE_ARM: &[Key<2>] = &[
    (0., [149., 77.]),
    (18., [103., 44.]),
    (34., [64., 27.]),
    (50., [53., 23.]),
    (60., [67., 30.]),
    (66., [88., 46.]),
    (71., [141., 90.]),
    (79., [150., 102.]),
    (95., [142., 87.]),
    (126., [149., 77.]),
];

pub struct Pose {
    pub frame: f32,
    pub px: f32,
    pub pz: f32,
    pub hop: f32,
    pub feet: [[f32; 3]; 2],
    lean: f32,
    turn: f32,
    stroke: [f32; 4],
    guide: [f32; 2],
    rotation: [f32; 4],
}

#[derive(Clone, Copy)]
pub struct RacketPose {
    pub hand: [f32; 3],
    pub angle: f32,
    pub roll: f32,
    pub yaw: f32,
}

impl RacketPose {
    pub fn point(&self, across: f32, along: f32, normal: f32) -> [f32; 3] {
        let (s, c) = self.angle.sin_cos();
        let (sr, cr) = self.roll.sin_cos();
        let lateral = cr * across + sr * normal;
        let depth = sr * across - cr * normal;
        let forward = s * along - c * depth;
        let (sy, cy) = self.yaw.sin_cos();
        [
            self.hand[0] + cy * lateral + sy * forward,
            self.hand[1] + c * along + s * depth,
            self.hand[2] + sy * lateral - cy * forward,
        ]
    }
}

impl Pose {
    pub fn at(frame: f32) -> Self {
        let [pz, hop, lean, turn] = track(BODY, frame);

        let [upper, fore, shaft, roll] = track(STROKE, frame);
        Self {
            frame,
            px: -0.35,
            pz,
            hop,
            lean: lean.to_radians(),
            turn: turn.to_radians(),
            feet: feet(frame),
            rotation: track(ROTATION, frame).map(f32::to_radians),
            stroke: [upper, fore, shaft, roll].map(f32::to_radians),
            guide: track(GUIDE_ARM, frame).map(f32::to_radians),
        }
    }

    pub fn torso(&self, p: [f32; 3]) -> [f32; 3] {
        let local_y = p[1] - self.hop - 0.84;
        let weight = (local_y / 0.36).clamp(0.0, 1.0);
        let (sy, cy) = (self.rotation[0] * (1.0 - weight) + self.turn * weight).sin_cos();
        let (sx, cx) = (self.lean * weight).sin_cos();
        let x = p[0] - self.px;
        let z = p[2] - self.pz;
        let depth = -sy * x + cy * z;
        [
            self.px + cy * x + sy * z,
            0.84 + self.hop + cx * local_y + sx * depth,
            self.pz - sx * local_y + cx * depth,
        ]
    }

    pub fn hip(&self, side: f32) -> [f32; 3] {
        let (s, c) = self.rotation[0].sin_cos();
        [
            self.px + c * side * 0.10,
            self.hop + 0.84,
            self.pz - s * side * 0.10,
        ]
    }
    pub fn foot_yaw(&self, side: f32) -> f32 {
        self.rotation[0] * if side < 0.0 { 0.54 } else { 1.08 }
    }

    pub fn gaze(&self) -> (f32, f32) {
        let eye = self.torso([self.px, 1.69 + self.hop, self.pz - 0.09]);
        let shuttle = shuttle_center(self.frame);
        let delta = super::sub(shuttle, eye);
        let yaw = (-delta[0]).atan2(-delta[2]).clamp(-0.87, 0.87);
        let pitch = delta[1].atan2(delta[0].hypot(delta[2])).clamp(-0.32, 0.94);
        // Ease back to the incoming-lob gaze after the shuttle has landed.
        let recover = ((self.frame - 103.0) / 23.0).clamp(0.0, 1.0);
        let blend = recover * recover * (3.0 - 2.0 * recover);
        let start = shuttle_center(0.0);
        let start_eye = Pose::at(0.0).torso([-0.35, 1.69, START_Z - 0.09]);
        let ready = super::sub(start, start_eye);
        (
            yaw * (1.0 - blend) + (-ready[0]).atan2(-ready[2]) * blend,
            pitch * (1.0 - blend) + ready[1].atan2(ready[0].hypot(ready[2])) * blend,
        )
    }

    pub fn arm(&self, right: bool) -> [[f32; 3]; 3] {
        let side = if right { 1.0 } else { -1.0 };
        let shoulder = self.torso([self.px + side * 0.20, 1.43 + self.hop, self.pz]);
        let [upper, fore] = if right {
            [self.stroke[0], self.stroke[1]]
        } else {
            self.guide
        };
        let segment = |origin: [f32; 3], angle: f32, yaw: f32, width: f32, length: f32| {
            let (s, c) = angle.sin_cos();
            let (sy, cy) = yaw.sin_cos();
            let unit = super::norm([side * width + sy * s, c, -cy * s]);
            std::array::from_fn(|i| origin[i] + unit[i] * length)
        };
        let elbow = segment(
            shoulder,
            upper,
            if right {
                self.rotation[1] - 0.32 * self.turn
            } else {
                -0.18 - 0.54 * self.turn
            },
            0.27,
            0.31,
        );
        let wrist = segment(
            elbow,
            fore,
            if right {
                self.rotation[2] - 0.15 * self.turn
            } else {
                -0.10 - 0.34 * self.turn
            },
            0.12,
            0.27,
        );
        [shoulder, elbow, wrist]
    }

    pub fn racket(&self) -> RacketPose {
        RacketPose {
            hand: self.arm(true)[2],
            angle: self.stroke[2],
            roll: self.stroke[3],
            yaw: self.rotation[3],
        }
    }
}

// The knee bends toward the same sideline as the toe on a loaded side-on leg.
pub fn knee(hip: [f32; 3], foot: [f32; 3], yaw: f32) -> [f32; 3] {
    let axis = super::norm(super::sub(foot, hip));
    let pole = [-yaw.sin(), 0.0, -yaw.cos()];
    let along = axis[0] * pole[0] + axis[2] * pole[2];
    let bend = super::norm(std::array::from_fn(|i| pole[i] - axis[i] * along));
    let distance2 = (0..3).map(|i| (foot[i] - hip[i]).powi(2)).sum::<f32>();
    let height = (0.409_f32.powi(2) - distance2 * 0.25).max(0.0).sqrt();
    std::array::from_fn(|i| (hip[i] + foot[i]) * 0.5 + height * bend[i])
}

pub fn shuttle_center(frame: f32) -> [f32; 3] {
    let hit = Pose::at(CONTACT).racket().point(0.0, 0.553, 0.014);
    if frame <= CONTACT {
        let t = (CONTACT - frame) / CONTACT;
        [
            hit[0] + 0.72 * t,
            hit[1] + 7.0 * t - 5.6 * t * t,
            hit[2] - 12.8 * t,
        ]
    } else if frame <= CONTACT + 28.0 {
        let t = ((frame - CONTACT) / 28.0).clamp(0.0, 1.0);
        [
            hit[0] + 0.9 * t,
            hit[1] * (1.0 - t) + 0.045 * t + 0.7 * t * (1.0 - t),
            hit[2] + (-5.7 - hit[2]) * t,
        ]
    } else {
        // Carry the shuttle into the next high feed at the far end of the hall.
        // Match both position and incoming velocity at the loop boundary.
        let span = END - CONTACT - 28.0;
        let t = ((frame - CONTACT - 28.0) / span).clamp(0.0, 1.0);
        let ease = t * t * (3.0 - 2.0 * t);
        let start = [hit[0] + 0.9, 0.045, -5.7];
        let end = [hit[0] + 0.72, hit[1] + 1.4, hit[2] - 12.8];
        let launch = [0.0, 0.21, -0.18];
        let arrive = [-0.72 / CONTACT, 4.2 / CONTACT, 12.8 / CONTACT];
        std::array::from_fn(|i| {
            start[i]
                + (end[i] - start[i]) * ease
                + span * t * (1.0 - t) * ((1.0 - t) * launch[i] - t * arrive[i])
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smash_meets_strings_above_athlete_then_clears_tape() {
        let pose = Pose::at(CONTACT);
        let bed = pose.racket().point(0.0, 0.553, 0.0);
        let cork = shuttle_center(CONTACT);
        let distance = (0..3)
            .map(|i| (bed[i] - cork[i]).powi(2))
            .sum::<f32>()
            .sqrt();
        assert!((distance - 0.014).abs() < 0.0001);
        assert!(pose.feet.iter().all(|p| p[1] > 1.0));
        assert!(bed[1] > pose.hop + 2.25);
        assert!(
            shuttle_center(CONTACT - 1.0)[2] < cork[2]
                && shuttle_center(CONTACT + 1.0)[2] < cork[2]
        );
        let mut prev = cork;
        for step in 1..=280 {
            let p = shuttle_center(CONTACT + step as f32 / 10.0);
            if p[2] <= 0.0 && prev[2] > 0.0 {
                assert!(p[1] > 1.55);
                assert!(p[1] < prev[1]);
                return;
            }
            prev = p;
        }
        panic!("shuttle did not cross net");
    }

    #[test]
    fn side_on_at_baseline_through_contact() {
        let ready = Pose::at(0.0);
        let loaded = Pose::at(54.0);
        assert!(loaded.pz - ready.pz > 2.5 && (loaded.feet[1][2] - 6.7).abs() < 0.08);
        for frame in [54.0, 65.0, 68.0, CONTACT] {
            let p = Pose::at(frame);
            let shoulders = super::super::sub(p.arm(true)[0], p.arm(false)[0]);
            assert!(
                shoulders[2] > 0.36 && shoulders[0].abs() < 0.105,
                "shoulders not along court at {frame}"
            );
        }
        let follow = Pose::at(89.0);
        assert!(follow.turn - loaded.turn > 115.0_f32.to_radians());
        assert!(shuttle_center(39.0)[1] > 5.0);
        for (a, b) in shuttle_center(0.0).into_iter().zip(shuttle_center(END)) {
            assert!((a - b).abs() < 1e-5);
        }
    }

    #[test]
    fn two_airborne_bounds_keep_right_foot_behind_until_strike() {
        for i in 0..=(CONTACT as u32 * 4) {
            let [left, right] = feet(i as f32 / 4.0);
            assert!(
                right[2] - left[2] > 0.33,
                "racket foot crossed at {}",
                i as f32 / 4.0
            );
        }
        for frame in [12.0, 35.0] {
            assert!(feet(frame).iter().all(|foot| foot[1] > 0.24));
        }
        for frame in [22.0, 50.0] {
            assert!(feet(frame).iter().all(|foot| (foot[1] - 0.10).abs() < 1e-6));
        }
        let [left, right] = feet(89.0);
        assert!(right[2] < left[2] && left[1] < right[1]);
    }

    #[test]
    fn landing_and_final_hold_return_to_ready() {
        let ready = Pose::at(0.0);
        let landing = Pose::at(93.0);
        assert!(landing.hop < -0.15);
        for foot in landing.feet {
            assert!((foot[1] - 0.1).abs() < 1e-6);
        }
        for frame in [126.0, 132.0, END] {
            let end = Pose::at(frame);
            assert_eq!(end.feet, ready.feet);
            for (a, b) in end
                .racket()
                .point(0.0, 0.553, 0.0)
                .into_iter()
                .zip(ready.racket().point(0.0, 0.553, 0.0))
            {
                assert!((a - b).abs() < 1e-5);
            }
        }
    }
}
