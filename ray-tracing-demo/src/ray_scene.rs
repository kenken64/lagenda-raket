use std::{mem, sync::mpsc, time::Instant};
use bytemuck::{Pod, Zeroable};
use wgpu::util::DeviceExt;

pub const WIDTH: u32 = 1920;
pub const HEIGHT: u32 = 1080;
const SHIRT_PNG: &[u8] = include_bytes!("../assets/badminton-shirt.png");

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct RaySettings {
    pub shadows: bool,
    pub camera_angle: f32,
    pub light_x: f32,
    pub camera_distance: f32,
    pub follow_player: bool,
    pub animate_player: bool,
    pub player_phase: f32,
    pub active: bool,
}

impl Default for RaySettings {
    fn default() -> Self { Self { shadows: true, camera_angle: 1.12, camera_distance: 7.1, follow_player:true, light_x: 1.5, animate_player: true, player_phase: 0.0, active: true } }
}

struct Mesh {
    vertices: Vec<[f32; 4]>,
    indices: Vec<u32>,
    materials: Vec<u32>,
}

mod motion;
use motion::{Pose,RacketPose};
pub use motion::{SECONDS as SMASH_SECONDS, END as SMASH_END, CONTACT as SMASH_CONTACT};
mod glb;
pub use glb::export_models;

impl Mesh {
    fn new() -> Self { Self { vertices: Vec::new(), indices: Vec::new(), materials: Vec::new() } }
    fn quad(&mut self, a: [f32; 3], b: [f32; 3], c: [f32; 3], d: [f32; 3], material: u32) {
        let start = self.vertices.len() as u32;
        for p in [a, b, c, d] { self.vertices.push([p[0], p[1], p[2], 1.0]); }
        self.indices.extend_from_slice(&[start, start + 1, start + 2, start, start + 2, start + 3]);
        self.materials.extend_from_slice(&[material, material]);
    }
    fn block(&mut self, min: [f32; 3], max: [f32; 3], material: u32) {
        let [x0, y0, z0] = min; let [x1, y1, z1] = max;
        self.quad([x0,y0,z0],[x1,y0,z0],[x1,y0,z1],[x0,y0,z1],material);
        self.quad([x0,y1,z0],[x0,y1,z1],[x1,y1,z1],[x1,y1,z0],material);
        self.quad([x0,y0,z0],[x0,y1,z0],[x1,y1,z0],[x1,y0,z0],material);
        self.quad([x0,y0,z1],[x1,y0,z1],[x1,y1,z1],[x0,y1,z1],material);
        self.quad([x0,y0,z0],[x0,y0,z1],[x0,y1,z1],[x0,y1,z0],material);
        self.quad([x1,y0,z0],[x1,y1,z0],[x1,y1,z1],[x1,y0,z1],material);
    }
    fn line_x(&mut self, z: f32, x0: f32, x1: f32) {
        self.quad([x0,0.0007,z-0.02],[x0,0.0007,z+0.02],[x1,0.0007,z+0.02],[x1,0.0007,z-0.02],2);
    }
    fn line_z(&mut self, x: f32, z0: f32, z1: f32) {
        self.quad([x-0.02,0.0006,z0],[x-0.02,0.0006,z1],[x+0.02,0.0006,z1],[x+0.02,0.0006,z0],2);
    }

    fn rod(&mut self, a: [f32; 3], b: [f32; 3], radius: f32, material: u32) {
        self.taper(a, b, radius, radius, material);
    }

    fn taper(&mut self, a:[f32;3], b:[f32;3], start_radius:f32, end_radius:f32, material:u32) {
        let direction = norm(sub(b, a));
        let guide = if direction[0].abs() > 0.9 { [0.0,1.0,0.0] } else { [1.0,0.0,0.0] };
        let side = norm(cross(direction, guide));
        let depth = norm(cross(direction, side));
        let ring = |center: [f32; 3], radius:f32, i: usize| {
            let (s, c) = (std::f32::consts::TAU * i as f32 / 12.0).sin_cos();
            std::array::from_fn(|axis| center[axis] + radius * (side[axis]*s + depth[axis]*c))
        };
        for i in 0..12 {
            self.quad(ring(a,start_radius,i),ring(b,end_radius,i),ring(b,end_radius,i+1),ring(a,start_radius,i+1),material);
        }
    }

    fn ellipsoid(&mut self, center: [f32; 3], radius: [f32; 3], material: u32) {
        let point = |latitude: usize, longitude: usize| {
            let (sp, cp) = (std::f32::consts::PI * latitude as f32 / 12.0).sin_cos();
            let (sa, ca) = (std::f32::consts::TAU * longitude as f32 / 20.0).sin_cos();
            [center[0]+radius[0]*sp*ca, center[1]+radius[1]*cp, center[2]+radius[2]*sp*sa]
        };
        for latitude in 0..12 { for longitude in 0..20 {
            self.quad(point(latitude,longitude),point(latitude,longitude+1),point(latitude+1,longitude+1),point(latitude+1,longitude),material);
        }}
    }
}

fn sports_hall(m: &mut Mesh) {
    m.block([-10.1,-0.12,-14.1],[10.1,-0.025,14.1],0);
    m.block([-10.15,7.7,-14.15],[10.15,7.8,14.15],14);
    for sign in [-1.0_f32,1.0] {
        let x = 10.0 * sign;
        let z = 14.0 * sign;
        m.block([x-0.1,0.0,-14.1],[x+0.1,7.7,14.1],12);
        m.block([-10.1,0.0,z-0.1],[10.1,7.7,z+0.1],12);
        for bay in -3..=3 {
            let mid = bay as f32 * 3.7;
            let inside = x - sign*0.14;
            m.block([inside-0.02,3.1,mid-1.72],[inside+0.02,5.55,mid+1.72],13);
            for offset in [-1.15,0.0,1.15] {
                m.block([inside-0.05,3.1,mid+offset-0.035],[inside+0.05,5.55,mid+offset+0.035],14);
            }
            m.block([inside-0.05,4.85,mid-1.72],[inside+0.05,4.9,mid+1.72],14);
        }
        // Benches against the end walls, with timber seats and steel feet.
        for bx in [-6.5,-2.8,2.8,6.5] {
            let bz = z - sign*1.1;
            m.block([bx-1.5,0.46,bz-0.23],[bx+1.5,0.52,bz+0.23],16);
            let back = bz + sign*0.23;
            m.block([bx-1.5,0.68,back-0.04],[bx+1.5,0.92,back+0.04],16);
            for dx in [-1.15,1.15] {
                m.block([bx+dx-0.04,0.0,bz-0.17],[bx+dx+0.04,0.48,bz+0.17],14);
                m.block([bx+dx-0.04,0.45,back-0.025],[bx+dx+0.04,0.88,back+0.025],14);
            }
        }
        let face = z - sign*0.15;
        m.block([-0.98,0.0,face-0.025],[0.98,2.22,face+0.025],14);
        for dx in [-0.47,0.47] {
            m.block([dx-0.44,0.02,face-0.04],[dx+0.44,2.17,face+0.04],18);
            m.block([dx-0.22,1.26,face-0.05],[dx+0.22,1.95,face+0.05],19);
            m.block([dx-0.33,0.95,face-0.06],[dx+0.33,0.99,face+0.06],6);
        }
    }
    for (x,y,w,h) in [(-3.4,3.45,0.15,1.14),(-2.79,3.45,0.15,1.14),(-3.4,4.46,0.76,0.14),
                       (-3.4,3.45,0.76,0.14),(-2.34,3.45,0.16,1.15),(-2.50,4.43,0.23,0.13)] {
        m.quad([x,y,-13.89],[x+w,y,-13.89],[x+w,y+h,-13.89],[x,y+h,-13.89],18);
    }
    for z in [-12.0,-6.0,0.0,6.0,12.0] {
        m.block([-10.0,6.72,z-0.07],[10.0,6.84,z+0.07],14);
        for i in -5..5 {
            let x = i as f32 * 2.0;
            m.rod([x,6.8,z],[x+1.0,7.68,z],0.045,14);
            m.rod([x+1.0,7.68,z],[x+2.0,6.8,z],0.045,14);
        }
        for x in [-4.0,4.0] {
            m.block([x-1.28,6.47,z-0.13],[x+1.28,6.72,z+0.13],14);
            m.block([x-1.2,6.45,z-0.1],[x+1.2,6.47,z+0.1],15);
        }
    }
}

fn court() -> Mesh {
    let mut m = Mesh::new();

    m.quad([-3.55,0.0,-7.20],[-3.55,0.0,7.20],[3.55,0.0,7.20],[3.55,0.0,-7.20],1);
    for x in [-3.05,3.05,-2.59,2.59] { m.line_z(x,-6.7,6.7); }
    for z in [-6.7,6.7,-5.94,5.94,-1.98,1.98] { m.line_x(z,-3.05,3.05); }
    for sign in [-1.0_f32,1.0] { m.line_z(0.0,(sign*6.7).min(sign*1.98),(sign*6.7).max(sign*1.98)); }
    // The shader resolves the fine net cord between these tape segments.
    for i in 0..24 {
        let x = -3.05 + 6.1*i as f32/24.0;
        let next = x + 6.1/24.0;
        let y = |v:f32| 1.524 + 0.026*(v/3.05).powi(2);
        m.quad([x,y(x)-0.04,0.0],[next,y(next)-0.04,0.0],[next,y(next),0.0],[x,y(x),0.0],4);
    }
    for x in [-3.08,3.08] {
        m.rod([x,0.01,0.0],[x,1.55,0.0],0.033,6);
        m.block([x-0.10,0.002,-0.12],[x+0.10,0.045,0.12],6);
    }
    m
}

fn player(m: &mut Mesh, pose: &Pose) {
    let first = m.vertices.len();
    let (px,pz,hop) = (pose.px,pose.pz,pose.hop);
    // Elliptical garment sections give the shirt a shoulder yoke and a cut hem.
    let rings = [(0.955,0.187,0.135),(0.995,0.199,0.142),(1.14,0.18,0.126),
                 (1.36,0.217,0.147),(1.438,0.226,0.132),(1.49,0.102,0.082),(1.505,0.071,0.073)];
    for (band, pair) in rings.windows(2).enumerate() {
        let point = |r:(f32,f32,f32), i:usize| {
            let (sn,cs) = (std::f32::consts::TAU*i as f32/28.0).sin_cos();
            let neckline=if r.0>=1.49 { 0.055*(-sn).max(0.0).powi(9) } else {0.0};
            [px+r.1*cs,hop+r.0-neckline,pz+r.2*sn]
        };
        for i in 0..28 {
            let start=m.vertices.len();
            m.quad(point(pair[0],i),point(pair[1],i),point(pair[1],i+1),point(pair[0],i+1),if band==5 {21} else {8});
            // Two 12-bit UV coordinates fit exactly in the unused vertex component.
            for (vertex,(segment,height)) in m.vertices[start..].iter_mut().zip([(i,pair[0].0),(i,pair[1].0),(i+1,pair[1].0),(i+1,pair[0].0)]) {
                let u=(segment as f32/28.0*4095.0).round();
                let v=((1.505-height)/0.55*4095.0).clamp(0.0,4095.0).round();
                vertex[3]=u*4096.0+v;
            }
        }
    }
    m.ellipsoid([px,0.895+hop,pz], [0.197,0.16,0.145],9);
    m.rod([px,1.46+hop,pz],[px,1.61+hop,pz-0.014],0.071,10);
    let head_start=m.vertices.len();
    m.ellipsoid([px,1.675+hop,pz-0.02],[0.103,0.139,0.103],10);
    m.ellipsoid([px,1.745+hop,pz],[0.108,0.084,0.105],11);
    for sign in [-1.0_f32,1.0] {
        m.ellipsoid([px+sign*0.099,1.669+hop,pz-0.01],[0.018,0.031,0.018],10);
        m.ellipsoid([px+sign*0.042,1.698+hop,pz-0.113],[0.014,0.005,0.006],11);
    }
    m.ellipsoid([px,1.657+hop,pz-0.122],[0.018,0.024,0.023],10);
    // Tilt and turn the trunk before attaching the world-space limbs.
    for vertex in &mut m.vertices[first..head_start] {
        let p = pose.torso([vertex[0],vertex[1],vertex[2]]);
        vertex[..3].copy_from_slice(&p);
    }
    let neck=pose.torso([px,1.566+hop,pz-0.014]);
    let (yaw,pitch)=pose.gaze();
    let (sy,cy)=yaw.sin_cos();
    let (sp,cp)=pitch.sin_cos();
    for vertex in &mut m.vertices[head_start..] {
        let x=vertex[0]-px;
        let y=vertex[1]-(1.566+hop);
        let z=vertex[2]-(pz-0.014);
        let depth=sp*y+cp*z;
        vertex[..3].copy_from_slice(&[neck[0]+cy*x+sy*depth,neck[1]+cp*y-sp*z,neck[2]-sy*x+cy*depth]);
    }
    for (dx,foot) in [-0.10,0.10].into_iter().zip(pose.feet) {
        let side=dx*10.0;
        let hip=pose.hip(side);
        let knee = motion::knee(hip,foot,pose.foot_yaw(side));
        let hem = std::array::from_fn(|i| hip[i]*0.46+knee[i]*0.54);
        m.taper(hip,hem,0.105,0.092,9);
        m.taper(hem,knee,0.080,0.061,10);
        m.ellipsoid(knee,[0.066,0.069,0.066],10);
        let calf = std::array::from_fn(|i| knee[i]*0.67+foot[i]*0.33);
        m.taper(knee,calf,0.060,0.069,10);
        m.taper(calf,foot,0.069,0.039,10);
        let sock = std::array::from_fn(|i| foot[i]*0.69+knee[i]*0.31);
        m.rod(foot,sock,0.056,4);
        let shoe_start=m.vertices.len();
        m.ellipsoid([foot[0],foot[1]-0.044,foot[2]-0.06],[0.076,0.055,0.147],4);
        m.ellipsoid([foot[0],foot[1]-0.07,foot[2]-0.06],[0.078,0.026,0.150],16);
        m.ellipsoid([foot[0],foot[1]-0.033,foot[2]+0.023],[0.072,0.047,0.055],20);
        let outside=if dx<0.0 {-1.0} else {1.0};
        m.quad([foot[0]+outside*0.072,foot[1]-0.035,foot[2]-0.095],
               [foot[0]+outside*0.076,foot[1]-0.052,foot[2]-0.089],
               [foot[0]+outside*0.072,foot[1]-0.042,foot[2]-0.014],
               [foot[0]+outside*0.069,foot[1]-0.018,foot[2]-0.011],21);
        let (s,c)=pose.foot_yaw(side).sin_cos();
        for p in &mut m.vertices[shoe_start..] {
            let x=p[0]-foot[0]; let z=p[2]-foot[2];
            p[0]=foot[0]+c*x+s*z; p[2]=foot[2]-s*x+c*z;
        }
    }
    for right in [false,true] {
        let [shoulder,elbow,hand] = pose.arm(right);
        m.taper(shoulder,elbow,0.073,0.060,10);
        m.taper(elbow,hand,0.060,0.035,10);
        m.ellipsoid(hand,[0.044,0.056,0.045],10);
        m.ellipsoid(shoulder,[0.094,0.096,0.093],20);
        let cuff = std::array::from_fn(|i| shoulder[i]*0.55+elbow[i]*0.45);
        m.taper(shoulder,cuff,0.086,0.081,20);
        let edge=std::array::from_fn(|i| cuff[i]*0.93+elbow[i]*0.07);
        m.taper(cuff,edge,0.0815,0.080,21);
        m.ellipsoid(elbow,[0.061;3],10);
    }
}

fn racket(m: &mut Mesh, pose: RacketPose) {
    let right_hand = pose.hand;
    let racket_point = |x:f32, y:f32| pose.point(x,y,0.0);
    m.rod(right_hand,racket_point(0.0,0.16),0.016,11);
    for i in 0..13 {
        let y = 0.009+i as f32*0.011;
        m.rod(racket_point(0.0,y),racket_point(0.0,y+0.002),0.0166,9);
    }
    m.taper(racket_point(0.0,0.147),racket_point(0.0,0.175),0.017,0.006,5);
    m.rod(racket_point(0.0,0.16),racket_point(0.0,0.42),0.005,6);
    let rim = |a:f32| racket_point(0.103*a.cos(),0.553+0.135*a.sin());
    for i in 0..28 {
        m.rod(rim(i as f32*std::f32::consts::TAU/28.0),rim((i+1) as f32*std::f32::consts::TAU/28.0),0.006,if (3..10).contains(&i) || (18..22).contains(&i) {9} else {5});
    }
    for i in -4..=4 {
        let f = i as f32/5.0;
        let span = (1.0-f*f).sqrt();
        m.rod(racket_point(f*0.103,0.553-span*0.135),racket_point(f*0.103,0.553+span*0.135),0.0016,7);
        m.rod(racket_point(-span*0.103,0.553+f*0.135),racket_point(span*0.103,0.553+f*0.135),0.0016,7);
    }
}

fn shuttle(m: &mut Mesh, cork:[f32;3]) {
    m.ellipsoid(cork,[0.014;3],4);
    for i in 0..16 {
        let a = i as f32*std::f32::consts::TAU/16.0;
        let feather = |r:f32, offset:f32, z:f32| [cork[0]+r*(a+offset).cos(),cork[1]+r*(a+offset).sin(),cork[2]+z];
        m.quad(feather(0.009,0.0,0.007),feather(0.023,-0.12,0.043),feather(0.032,0.12,0.071),feather(0.031,0.36,0.066),4);
    }
}

fn moving_geometry(m: &mut Mesh, phase:f32) {
    let frame = phase * motion::END;
    let pose = Pose::at(frame);
    player(m,&pose);
    racket(m,pose.racket());
    let first = m.vertices.len();
    let cork = motion::shuttle_center(frame);
    shuttle(m,[0.0;3]);
    // Feathers trail the cork through the incoming lob and outgoing smash.
    let tangent_frame = frame;
    let delta = sub(motion::shuttle_center((tangent_frame+0.1).rem_euclid(motion::END)),motion::shuttle_center(tangent_frame));
    let tail = norm(delta.map(|v| -v));
    let side = norm(cross([0.0,1.0,0.0],tail));
    let up = cross(tail,side);
    for vertex in &mut m.vertices[first..] {
        let [x,y,z,_] = *vertex;
        for i in 0..3 { vertex[i]=cork[i]+side[i]*x+up[i]*y+tail[i]*z; }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Uniforms { eye: [f32;4], forward:[f32;4], right:[f32;4], up:[f32;4], light:[f32;4], params:[f32;4] }

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct FrameUniforms { current:Uniforms, previous:Uniforms }

fn sub(a:[f32;3],b:[f32;3])->[f32;3]{[a[0]-b[0],a[1]-b[1],a[2]-b[2]]}
fn cross(a:[f32;3],b:[f32;3])->[f32;3]{[a[1]*b[2]-a[2]*b[1],a[2]*b[0]-a[0]*b[2],a[0]*b[1]-a[1]*b[0]]}
fn norm(a:[f32;3])->[f32;3]{let l=(a[0]*a[0]+a[1]*a[1]+a[2]*a[2]).sqrt();[a[0]/l,a[1]/l,a[2]/l]}
fn v4(a:[f32;3])->[f32;4]{[a[0],a[1],a[2],0.0]}

fn uniforms(settings: RaySettings, phase:f32) -> Uniforms {
    let distance = settings.camera_distance;
    let close = ((10.1-distance)/6.6).clamp(0.0,1.0);
    let mut focus = [-0.2*close,1.02+0.82*close,0.3+2.83*close];
    let mut yaw=settings.camera_angle;
    if settings.follow_player {
        let frame=phase*motion::END;
        // Sample the same timeline on scrubs and playback. The short weighted
        // window softens bounce and pans ahead of the athlete's retreat.
        let mut z=0.0;
        let mut height=0.0;
        for (offset,weight) in [(-8.0,0.125),(-4.0,0.25),(0.0,0.25),(4.0,0.25),(8.0,0.125)] {
            let pose=Pose::at((frame+offset).rem_euclid(motion::END));
            z+=weight*pose.pz;
            height+=weight*pose.hop;
        }
        let retreat=((z-motion::START_Z)/(6.43-motion::START_Z)).clamp(0.0,1.0);
        focus=[-0.32,1.26+0.22*close+height*0.48,z-0.27-(1.0-close)*1.28];
        yaw+=settings.camera_angle.signum()*0.14*retreat;
    }
    let eye=[(focus[0]+yaw.sin()*distance).clamp(-9.56,9.56),
             focus[1]+0.28+distance*0.14,
             (focus[2]+yaw.cos()*distance).clamp(-13.60,13.60)];
    let forward=norm(sub(focus,eye));
    let right=norm(cross(forward,[0.0,1.0,0.0]));
    let up=norm(cross(right,forward));
    Uniforms { eye:[eye[0],eye[1],eye[2],1.0], forward:v4(forward),right:v4(right),up:v4(up),
        light:[settings.light_x,6.5,1.6,1.0],params:[if settings.shadows {1.0}else{0.0},0.51,0.0,0.0] }
}

pub struct RayRenderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    gpu: String,
    uniform_buffer: wgpu::Buffer,
    output: wgpu::Texture,
    readback: wgpu::Buffer,
    bind_groups: [wgpu::BindGroup;2],
    history_index:usize,
    previous:Option<(RaySettings,f32,Uniforms)>,
    static_triangles:u32,
    pipeline: wgpu::ComputePipeline,
    blas: wgpu::Blas,
    tlas: wgpu::Tlas,
    geometry_size: wgpu::BlasTriangleGeometrySizeDescriptor,
    vertex_buffer: wgpu::Buffer,
    player_vertex_offset: u64,
    _index_buffer: wgpu::Buffer,
    _material_buffer: wgpu::Buffer,
}

impl RayRenderer {
    pub fn request_gpu() -> Result<eframe::egui_wgpu::WgpuSetupExisting,String> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor { backends: wgpu::Backends::VULKAN, ..Default::default() });
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions { power_preference: wgpu::PowerPreference::HighPerformance, compatible_surface: None, force_fallback_adapter: false }))
            .map_err(|e| format!("No Vulkan adapter: {e}"))?;
        if !adapter.features().contains(wgpu::Features::EXPERIMENTAL_RAY_QUERY) {
            return Err(format!("{} does not expose wgpu hardware ray queries", adapter.get_info().name));
        }

        let (device,queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("Badminton ray tracing device"),
            required_features: wgpu::Features::EXPERIMENTAL_RAY_QUERY,
            required_limits: wgpu::Limits::default().using_minimum_supported_acceleration_structure_values(),
            // wgpu 27 requires explicit opt-in for the experimental ray-query API.
            experimental_features: unsafe { wgpu::ExperimentalFeatures::enabled() },
            memory_hints: Default::default(), trace: Default::default(),
        })).map_err(|e| format!("Could not request ray tracing device: {e}"))?;
        Ok(eframe::egui_wgpu::WgpuSetupExisting {instance,adapter,device,queue})
    }

    pub fn new() -> Result<Self,String> {
        let setup=Self::request_gpu()?;
        Self::on_device(setup.device,setup.queue,setup.adapter.get_info().name)
    }

    pub fn on_device(device:wgpu::Device,queue:wgpu::Queue,gpu:String) -> Result<Self,String> {
        let mut mesh = court();
        sports_hall(&mut mesh);
        let static_triangles=mesh.materials.len() as u32;
        let player_vertex_offset = (mesh.vertices.len() * mem::size_of::<[f32;4]>()) as u64;
        moving_geometry(&mut mesh, 0.0);
        let vertex_buffer=device.create_buffer_init(&wgpu::util::BufferInitDescriptor {label:Some("Court and player vertices"),contents:bytemuck::cast_slice(&mesh.vertices),usage:wgpu::BufferUsages::BLAS_INPUT|wgpu::BufferUsages::STORAGE|wgpu::BufferUsages::COPY_DST});
        let index_buffer=device.create_buffer_init(&wgpu::util::BufferInitDescriptor {label:Some("Court indices"),contents:bytemuck::cast_slice(&mesh.indices),usage:wgpu::BufferUsages::BLAS_INPUT|wgpu::BufferUsages::STORAGE});
        let material_buffer=device.create_buffer_init(&wgpu::util::BufferInitDescriptor {label:Some("Court materials"),contents:bytemuck::cast_slice(&mesh.materials),usage:wgpu::BufferUsages::STORAGE});
        let geometry_size=wgpu::BlasTriangleGeometrySizeDescriptor {vertex_format:wgpu::VertexFormat::Float32x3,vertex_count:mesh.vertices.len() as u32,
            index_format:Some(wgpu::IndexFormat::Uint32),index_count:Some(mesh.indices.len() as u32),flags:wgpu::AccelerationStructureGeometryFlags::OPAQUE};
        let blas=device.create_blas(&wgpu::CreateBlasDescriptor {label:Some("Court BLAS"),flags:wgpu::AccelerationStructureFlags::PREFER_FAST_TRACE,update_mode:wgpu::AccelerationStructureUpdateMode::Build},
            wgpu::BlasGeometrySizeDescriptors::Triangles {descriptors:vec![geometry_size.clone()]});
        let mut tlas=device.create_tlas(&wgpu::CreateTlasDescriptor {label:Some("Court TLAS"),max_instances:1,flags:wgpu::AccelerationStructureFlags::PREFER_FAST_TRACE,update_mode:wgpu::AccelerationStructureUpdateMode::Build});
        tlas[0]=Some(wgpu::TlasInstance::new(&blas,[1.0,0.0,0.0,0.0, 0.0,1.0,0.0,0.0, 0.0,0.0,1.0,0.0],0,0xff));
        let mut encoder=device.create_command_encoder(&wgpu::CommandEncoderDescriptor {label:Some("Build court BVH")});
        encoder.build_acceleration_structures(Some(&wgpu::BlasBuildEntry {blas:&blas,geometry:wgpu::BlasGeometries::TriangleGeometries(vec![wgpu::BlasTriangleGeometry {
            size:&geometry_size,vertex_buffer:&vertex_buffer,first_vertex:0,vertex_stride:mem::size_of::<[f32;4]>() as u64,
            index_buffer:Some(&index_buffer),first_index:Some(0),transform_buffer:None,transform_buffer_offset:None,
        }])}),Some(&tlas));
        queue.submit(Some(encoder.finish()));
        let initial=uniforms(RaySettings::default(),0.0);
        let uniform_buffer=device.create_buffer_init(&wgpu::util::BufferInitDescriptor {label:Some("Camera and light"),contents:bytemuck::bytes_of(&FrameUniforms {current:initial,previous:initial}),usage:wgpu::BufferUsages::UNIFORM|wgpu::BufferUsages::COPY_DST});
        let output=device.create_texture(&wgpu::TextureDescriptor {label:Some("Ray-traced image"),size:wgpu::Extent3d {width:WIDTH,height:HEIGHT,depth_or_array_layers:1},
            mip_level_count:1,sample_count:1,dimension:wgpu::TextureDimension::D2,format:wgpu::TextureFormat::Rgba8Unorm,
            usage:wgpu::TextureUsages::TEXTURE_BINDING|wgpu::TextureUsages::STORAGE_BINDING|wgpu::TextureUsages::COPY_SRC,view_formats:&[]});
        let output_view=output.create_view(&wgpu::TextureViewDescriptor::default());
        let mut mip=image::load_from_memory(SHIRT_PNG).map_err(|e|e.to_string())?.to_rgba8();
        let (width,height)=mip.dimensions();
        let levels=width.max(height).ilog2()+1;
        let mut mip_data=Vec::new();
        for level in 0..levels {
            mip_data.extend_from_slice(mip.as_raw());
            if level+1<levels {
                mip=image::imageops::resize(&mip,(mip.width()/2).max(1),(mip.height()/2).max(1),image::imageops::FilterType::Triangle);
            }
        }
        let shirt=device.create_texture_with_data(&queue,&wgpu::TextureDescriptor {
            label:Some("Badminton knit"),size:wgpu::Extent3d {width,height,depth_or_array_layers:1},
            mip_level_count:levels,sample_count:1,dimension:wgpu::TextureDimension::D2,format:wgpu::TextureFormat::Rgba8UnormSrgb,
            usage:wgpu::TextureUsages::TEXTURE_BINDING,view_formats:&[],
        },wgpu::util::TextureDataOrder::LayerMajor,&mip_data).create_view(&Default::default());
        let textile_sampler=device.create_sampler(&wgpu::SamplerDescriptor {label:Some("Knit mip filter"),
            mag_filter:wgpu::FilterMode::Linear,min_filter:wgpu::FilterMode::Linear,mipmap_filter:wgpu::FilterMode::Linear,..Default::default()});
        let history_views = [0,1].map(|_| device.create_texture(&wgpu::TextureDescriptor {
            label:Some("Previous shaded color and surface depth"),size:output.size(),mip_level_count:1,
            sample_count:1,dimension:wgpu::TextureDimension::D2,format:wgpu::TextureFormat::Rgba16Float,
            usage:wgpu::TextureUsages::TEXTURE_BINDING|wgpu::TextureUsages::STORAGE_BINDING,view_formats:&[],
        }).create_view(&Default::default()));
        let readback=device.create_buffer(&wgpu::BufferDescriptor {label:Some("Ray-traced readback"),size:(WIDTH*HEIGHT*4) as u64,usage:wgpu::BufferUsages::COPY_DST|wgpu::BufferUsages::MAP_READ,mapped_at_creation:false});
        let layout=device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {label:Some("Ray tracing bindings"),entries:&[
            wgpu::BindGroupLayoutEntry {binding:0,visibility:wgpu::ShaderStages::COMPUTE,ty:wgpu::BindingType::Buffer {ty:wgpu::BufferBindingType::Uniform,has_dynamic_offset:false,min_binding_size:None},count:None},
            wgpu::BindGroupLayoutEntry {binding:1,visibility:wgpu::ShaderStages::COMPUTE,ty:wgpu::BindingType::StorageTexture {access:wgpu::StorageTextureAccess::WriteOnly,format:wgpu::TextureFormat::Rgba8Unorm,view_dimension:wgpu::TextureViewDimension::D2},count:None},
            wgpu::BindGroupLayoutEntry {binding:2,visibility:wgpu::ShaderStages::COMPUTE,ty:wgpu::BindingType::AccelerationStructure {vertex_return:false},count:None},
            wgpu::BindGroupLayoutEntry {binding:3,visibility:wgpu::ShaderStages::COMPUTE,ty:wgpu::BindingType::Buffer {ty:wgpu::BufferBindingType::Storage {read_only:true},has_dynamic_offset:false,min_binding_size:None},count:None},
            wgpu::BindGroupLayoutEntry {binding:4,visibility:wgpu::ShaderStages::COMPUTE,ty:wgpu::BindingType::Buffer {ty:wgpu::BufferBindingType::Storage {read_only:true},has_dynamic_offset:false,min_binding_size:None},count:None},
            wgpu::BindGroupLayoutEntry {binding:5,visibility:wgpu::ShaderStages::COMPUTE,ty:wgpu::BindingType::Buffer {ty:wgpu::BufferBindingType::Storage {read_only:true},has_dynamic_offset:false,min_binding_size:None},count:None},
            wgpu::BindGroupLayoutEntry {binding:6,visibility:wgpu::ShaderStages::COMPUTE,ty:wgpu::BindingType::Texture {
                sample_type:wgpu::TextureSampleType::Float{filterable:false},view_dimension:wgpu::TextureViewDimension::D2,multisampled:false},count:None},
            wgpu::BindGroupLayoutEntry {binding:7,visibility:wgpu::ShaderStages::COMPUTE,ty:wgpu::BindingType::StorageTexture {
                access:wgpu::StorageTextureAccess::WriteOnly,format:wgpu::TextureFormat::Rgba16Float,view_dimension:wgpu::TextureViewDimension::D2},count:None},
            wgpu::BindGroupLayoutEntry {binding:8,visibility:wgpu::ShaderStages::COMPUTE,ty:wgpu::BindingType::Texture {
                sample_type:wgpu::TextureSampleType::Float{filterable:true},view_dimension:wgpu::TextureViewDimension::D2,multisampled:false},count:None},
            wgpu::BindGroupLayoutEntry {binding:9,visibility:wgpu::ShaderStages::COMPUTE,ty:wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),count:None},
        ]});
        let bind_groups=[0usize,1].map(|i| device.create_bind_group(&wgpu::BindGroupDescriptor {label:Some("Court bindings"),layout:&layout,entries:&[
            wgpu::BindGroupEntry {binding:0,resource:uniform_buffer.as_entire_binding()},
            wgpu::BindGroupEntry {binding:1,resource:wgpu::BindingResource::TextureView(&output_view)},
            wgpu::BindGroupEntry {binding:2,resource:wgpu::BindingResource::AccelerationStructure(&tlas)},
            wgpu::BindGroupEntry {binding:3,resource:vertex_buffer.as_entire_binding()},
            wgpu::BindGroupEntry {binding:4,resource:index_buffer.as_entire_binding()},
            wgpu::BindGroupEntry {binding:5,resource:material_buffer.as_entire_binding()},
            wgpu::BindGroupEntry {binding:6,resource:wgpu::BindingResource::TextureView(&history_views[i])},
            wgpu::BindGroupEntry {binding:7,resource:wgpu::BindingResource::TextureView(&history_views[1-i])},
            wgpu::BindGroupEntry {binding:8,resource:wgpu::BindingResource::TextureView(&shirt)},
            wgpu::BindGroupEntry {binding:9,resource:wgpu::BindingResource::Sampler(&textile_sampler)},
        ]}));
        let shader=device.create_shader_module(wgpu::include_wgsl!("ray_scene.wgsl"));
        let pipeline_layout=device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {label:Some("Ray tracing pipeline layout"),bind_group_layouts:&[&layout],push_constant_ranges:&[]});
        let pipeline=device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {label:Some("Ray tracing compute"),layout:Some(&pipeline_layout),module:&shader,entry_point:Some("main"),compilation_options:Default::default(),cache:None});
        Ok(Self {device,queue,gpu,uniform_buffer,output,readback,bind_groups,history_index:0,previous:None,static_triangles,pipeline,blas,tlas,geometry_size,vertex_buffer,player_vertex_offset,_index_buffer:index_buffer,_material_buffer:material_buffer})
    }

    pub fn gpu(&self)->&str { &self.gpu }

    pub fn render(&mut self, settings:RaySettings, phase:f32) -> Result<(Vec<u8>,f32),String> {
        self.render_frame(settings,phase,false)
    }

    pub fn render_live(&mut self, settings:RaySettings, phase:f32) -> Result<(Vec<u8>,f32),String> {
        self.render_frame(settings,phase,true)
    }

    fn render_frame(&mut self, settings:RaySettings, phase:f32, live:bool) -> Result<(Vec<u8>,f32),String> {
        let start=Instant::now();
        let mut encoder=self.encode_frame(settings,phase,live);
        encoder.copy_texture_to_buffer(wgpu::TexelCopyTextureInfo {texture:&self.output,mip_level:0,origin:wgpu::Origin3d::ZERO,aspect:wgpu::TextureAspect::All},
            wgpu::TexelCopyBufferInfo {buffer:&self.readback,layout:wgpu::TexelCopyBufferLayout {offset:0,bytes_per_row:Some(WIDTH*4),rows_per_image:Some(HEIGHT)}},
            wgpu::Extent3d {width:WIDTH,height:HEIGHT,depth_or_array_layers:1});
        self.queue.submit(Some(encoder.finish()));
        let (sender,receiver)=mpsc::channel();
        self.readback.slice(..).map_async(wgpu::MapMode::Read,move|result| {let _=sender.send(result);});
        self.device.poll(wgpu::PollType::wait_indefinitely()).map_err(|e|format!("GPU poll: {e}"))?;
        receiver.recv().map_err(|e|format!("GPU readback channel: {e}"))?.map_err(|e|format!("GPU readback: {e}"))?;
        let bytes=self.readback.slice(..).get_mapped_range().to_vec();
        self.readback.unmap();
        Ok((bytes,start.elapsed().as_secs_f32()*1000.0))
    }
    pub fn display_view(&self) -> wgpu::TextureView {
        self.output.create_view(&Default::default())
    }

    pub fn draw(&mut self, settings:RaySettings) {
        let encoder=self.encode_frame(settings,settings.player_phase,true);
        self.queue.submit(Some(encoder.finish()));
    }

    fn encode_frame(&mut self, settings:RaySettings, phase:f32, live:bool) -> wgpu::CommandEncoder {
        let mut mesh = Mesh::new();
        moving_geometry(&mut mesh, phase);
        self.queue.write_buffer(&self.vertex_buffer,self.player_vertex_offset,bytemuck::cast_slice(&mesh.vertices));
        let mut current=uniforms(settings,phase);
        current.params[2]=self.static_triangles as f32;
        let previous=self.previous.filter(|(prior,last,_)| {
            let advance=(phase-last).rem_euclid(1.0);
            live && settings.animate_player && prior.animate_player && advance>0.0 && advance<0.06 &&
                prior.follow_player==settings.follow_player && prior.light_x==settings.light_x &&
                prior.shadows==settings.shadows && prior.camera_distance==settings.camera_distance &&
                prior.camera_angle==settings.camera_angle
        });
        current.params[3]=if previous.is_some() {1.0} else {0.0};
        let old_camera=previous.map(|(_,_,camera)| camera).unwrap_or(current);
        self.queue.write_buffer(&self.uniform_buffer,0,bytemuck::bytes_of(&FrameUniforms {current,previous:old_camera}));
        let mut encoder=self.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {label:Some("Render court")});
        encoder.build_acceleration_structures(Some(&wgpu::BlasBuildEntry {blas:&self.blas,geometry:wgpu::BlasGeometries::TriangleGeometries(vec![wgpu::BlasTriangleGeometry {
            size:&self.geometry_size,vertex_buffer:&self.vertex_buffer,first_vertex:0,vertex_stride:mem::size_of::<[f32;4]>() as u64,
            index_buffer:Some(&self._index_buffer),first_index:Some(0),transform_buffer:None,transform_buffer_offset:None,
        }])}),Some(&self.tlas));
        { let mut pass=encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {label:Some("Ray query pass"),timestamp_writes:None});
            pass.set_pipeline(&self.pipeline); pass.set_bind_group(0,&self.bind_groups[self.history_index],&[]); pass.dispatch_workgroups(WIDTH.div_ceil(8),HEIGHT.div_ceil(8),1); }
        self.previous=live.then_some((settings,phase,current));
        self.history_index=1-self.history_index;
        encoder
    }

}
