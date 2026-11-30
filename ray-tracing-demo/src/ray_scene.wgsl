struct Uniforms {
    eye: vec4<f32>,
    forward: vec4<f32>,
    right: vec4<f32>,
    up: vec4<f32>,
    light: vec4<f32>,
    params: vec4<f32>,
};
struct FrameUniforms { current: Uniforms, previous: Uniforms };
@group(0) @binding(0) var<uniform> frame: FrameUniforms;
@group(0) @binding(1) var output: texture_storage_2d<rgba8unorm, write>;
@group(0) @binding(2) var scene: acceleration_structure;
@group(0) @binding(3) var<storage, read> vertices: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read> indices: array<u32>;
@group(0) @binding(5) var<storage, read> materials: array<u32>;

@group(0) @binding(6) var past: texture_2d<f32>;
@group(0) @binding(7) var next_history: texture_storage_2d<rgba16float,write>;

@group(0) @binding(8) var shirt: texture_2d<f32>;
@group(0) @binding(9) var textile_filter: sampler;

fn garment_uv(value:f32) -> vec2<f32> {
    let packed=u32(value);
    return vec2<f32>(f32(packed>>12u),f32(packed&4095u))/4095.0;
}

// Linear-light reflectance. Procedural patterns use metre-scale world coordinates.
fn hash(p: vec2<f32>) -> f32 {
    let v = fract(vec3<f32>(p.xyx) * vec3<f32>(0.1031, 0.1030, 0.0973));
    let q = v + dot(v, v.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn surface(id: u32, p: vec3<f32>) -> vec3<f32> {
    switch id {
        case 0u: {
            let row = floor(p.x / 0.125);
            let along = p.z * 0.54 + hash(vec2<f32>(row, 5.0));
            let board = hash(vec2<f32>(row, floor(along)));
            let fiber = sin(103.0*p.x + 2.4*sin(1.4*p.z + board*22.0));
            let seam = min(min(fract(along),1.0-fract(along))*1.85,
                           min(fract(p.x*8.0),1.0-fract(p.x*8.0))*0.125);
            return vec3<f32>(0.40,0.215,0.094)*(0.83+0.27*board+0.045*fiber)
                *mix(0.81,1.0,smoothstep(0.0,0.004,seam));
        }
        case 1u: { return vec3<f32>(0.020,0.146,0.081)*(0.97+0.03*sin(p.z*3.2)); }
        case 2u,4u,7u: { return vec3<f32>(0.82,0.85,0.81); }
        case 5u: { return vec3<f32>(0.88,0.91,0.90); }
        case 6u: { return vec3<f32>(0.18,0.23,0.26); }
        case 8u: { return vec3<f32>(0.017,0.20,0.20); }
        case 9u: { return vec3<f32>(0.021,0.039,0.075); }
        case 10u: { return vec3<f32>(0.50,0.235,0.125); }
        case 11u: { return vec3<f32>(0.025,0.018,0.015); }
        case 12u: {
            let across = select(p.x,p.z,abs(p.x)>9.85);
            if (p.y<2.45) {
                let edge = abs(fract(across/1.05)-0.5);
                let trim = select(1.0,0.54,edge>0.49 || p.y<0.13);
                return vec3<f32>(0.049,0.115,0.119)*trim;
            }
            if (p.y<2.54) { return vec3<f32>(0.28,0.19,0.10); }
            let slat = fract(across/0.107);
            return vec3<f32>(0.45,0.33,0.218)*(0.90+0.10*hash(vec2<f32>(floor(across/0.107),1.0)))
                *mix(0.58,1.0,smoothstep(0.01,0.15,slat));
        }
        case 13u: { return vec3<f32>(0.70,1.02,1.22)*mix(0.68,1.25,smoothstep(3.1,5.5,p.y)); }
        case 14u: { return vec3<f32>(0.10,0.135,0.145); }
        case 15u: { return vec3<f32>(5.6,4.92,3.9); }
        case 16u: { return vec3<f32>(0.47,0.255,0.11); }
        case 18u: { return vec3<f32>(0.16,0.23,0.22); }
        case 20u: {return vec3<f32>(0.008,0.282,0.268);}
        case 21u: {return vec3<f32>(0.135,0.69,0.52);}
        case 19u: { return vec3<f32>(0.072,0.14,0.17); }
        default: { return vec3<f32>(0.33); }
    }
}

// Integral of a periodic rectangular pulse. Averaging over the ray footprint
// preserves the fine net threads as the camera orbits and the mesh recedes.
fn cord_integral(t: f32) -> f32 {
    return floor(t)*0.085 + min(fract(t),0.085);
}

fn net_coverage(origin: vec3<f32>, dir: vec3<f32>, limit: f32, cone: f32) -> f32 {
    if (abs(dir.z)<0.0001) { return 0.0; }
    let t = -origin.z/dir.z;
    let p = origin + dir*t;
    let top = 1.524+0.026*(p.x/3.05)*(p.x/3.05);
    if (t<=0.002 || t>=limit || abs(p.x)>3.05 || p.y>top-0.038 || p.y<top-0.76) { return 0.0; }
    let cell = vec2<f32>(p.x, p.y-top)/0.019;
    let span = clamp(t*cone/(0.019*abs(dir.z)),0.04,20.0);
    let x = (cord_integral(cell.x+span*0.5)-cord_integral(cell.x-span*0.5))/span;
    let y = (cord_integral(cell.y+span*0.5)-cord_integral(cell.y-span*0.5))/span;
    return clamp(x+y-x*y,0.0,1.0);
}

fn visibility(origin: vec3<f32>, dir: vec3<f32>, distance: f32) -> f32 {
    if (frame.current.params.x<0.5) { return 1.0; }
    var ray: ray_query;
    rayQueryInitialize(&ray,scene,RayDesc(4u,0xffu,0.001,distance-0.004,origin,dir));
    rayQueryProceed(&ray);
    if (rayQueryGetCommittedIntersection(&ray).kind!=RAY_QUERY_INTERSECTION_NONE) { return 0.0; }
    return 1.0-net_coverage(origin,dir,distance,0.009);
}

fn reflection(origin: vec3<f32>, dir: vec3<f32>) -> vec3<f32> {
    var ray: ray_query;
    rayQueryInitialize(&ray,scene,RayDesc(0u,0xffu,0.001,60.0,origin,dir));
    rayQueryProceed(&ray);
    let hit = rayQueryGetCommittedIntersection(&ray);
    if (hit.kind==RAY_QUERY_INTERSECTION_NONE) { return vec3<f32>(0.35,0.44,0.55); }
    let id = materials[hit.primitive_index];
    let p = origin+hit.t*dir;
    let incoming = surface(id,p)*select(0.45,1.0,id==13u || id==15u);
    return mix(incoming,vec3<f32>(0.034),net_coverage(origin,dir,hit.t,0.003));
}

fn shade(uv: vec2<f32>, size: vec2<f32>, sample_id: f32) -> vec4<f32> {
    let xy = vec2<f32>((2.0*uv.x-1.0)*size.x/size.y,1.0-2.0*uv.y);
    let dir = normalize(frame.current.forward.xyz + frame.current.params.y*(frame.current.right.xyz*xy.x+frame.current.up.xyz*xy.y));
    var ray: ray_query;
    rayQueryInitialize(&ray,scene,RayDesc(0u,0xffu,0.006,100.0,frame.current.eye.xyz,dir));
    rayQueryProceed(&ray);
    let hit = rayQueryGetCommittedIntersection(&ray);
    if (hit.kind==RAY_QUERY_INTERSECTION_NONE) { return vec4<f32>(0.32,0.42,0.55,-1.0); }
    let id = materials[hit.primitive_index];
    let p = frame.current.eye.xyz+dir*hit.t;
    var base = surface(id,p);
    if (id==8u) {
        let i=3u*hit.primitive_index;
        let a=garment_uv(vertices[indices[i]].w);
        let b=garment_uv(vertices[indices[i+1u]].w);
        let c=garment_uv(vertices[indices[i+2u]].w);
        let st=a+(b-a)*hit.barycentrics.x+(c-a)*hit.barycentrics.y;
        let footprint=hit.t*(2.0*frame.current.params.y/size.y)*1050.0;
        base=textureSampleLevel(shirt,textile_filter,st,log2(max(1.0,footprint))).rgb;
    }
    var result = base;
    if (id!=13u && id!=15u) {
        let i = 3u*hit.primitive_index;
        let a = vertices[indices[i]].xyz;
        var n = normalize(cross(vertices[indices[i+1u]].xyz-a,vertices[indices[i+2u]].xyz-a));
        n = faceForward(n,dir,n);
        let origin = p+n*0.001;
        let nv = max(dot(n,-dir),0.001);
        let roughness = select(select(0.76,0.32,id==6u || id==5u),0.26,id==0u);
        let alpha2 = pow(roughness,4.0);
        result = base*mix(vec3<f32>(0.13,0.12,0.105),vec3<f32>(0.27,0.32,0.36),n.y*0.5+0.5);
        // Sample the warm bank over the court and the daylight from the side glazing.
        // Fixed stratification keeps the penumbra stable when the player is paused.
        for (var j=0u; j<6u; j++) {
            let offset = fract(vec2<f32>(f32(j)*0.61803+sample_id*0.5,f32(j)*0.41421+sample_id*0.37)+0.19)-0.5;
            var lamp = frame.current.light.xyz + vec3<f32>(offset.x*1.85,-0.14,offset.y*0.66);
            var power = vec3<f32>(85.0,74.0,58.0)/3.0;
            if (j>=3u) {
                lamp = vec3<f32>(-9.78,4.4+offset.y*2.2,clamp(p.z,-10.5,10.5)+offset.x*7.0);
                power = vec3<f32>(65.0,83.0,100.0)/3.0 * smoothstep(0.1,5.0,p.x+9.78);
            }
            let delta = lamp-p;
            let d2 = dot(delta,delta);
            let l = delta*inverseSqrt(d2);
            let nl = dot(n,l);
            if (nl>0.0) {
                let h = normalize(l-dir);
                let nh = max(dot(n,h),0.0);
                let denom = nh*nh*(alpha2-1.0)+1.0;
                let distribution = alpha2/(3.14159*denom*denom);
                let k = (roughness+1.0)*(roughness+1.0)*0.125;
                let masking = 0.25/((nv*(1.0-k)+k)*(nl*(1.0-k)+k));
                let f = 0.038+0.962*pow(1.0-max(dot(-dir,h),0.0),5.0);
                result += (base + vec3<f32>(distribution*masking*f))*nl*power
                    *visibility(origin,l,sqrt(d2))/(d2+3.0);
            }
        }
        if (id==0u || id==1u || id==2u) {
            let reflected = reflect(dir,n);
            let fresnel = 0.042 + 0.958*pow(1.0-nv,5.0);
            let sheen = select(0.075,0.50,id==0u)*fresnel;
            // Two spread directions per subpixel soften reflections in the lacquer.
            let spread = select(0.047,0.025,id==0u);
            let tangent = normalize(cross(reflected,vec3<f32>(0.0,1.0,0.001)));
            let bitangent = cross(reflected,tangent);
            let axis = select(tangent,bitangent,sample_id>0.5)*spread;
            let room = (reflection(origin,normalize(reflected+axis))+reflection(origin,normalize(reflected-axis)))*0.5;
            result = mix(result,room,sheen);
        }
    }
    let rgb=mix(result,vec3<f32>(0.021,0.028,0.027),net_coverage(frame.current.eye.xyz,dir,hit.t,2.0*frame.current.params.y/size.y));
    return vec4<f32>(rgb, select(-hit.t,hit.t,hit.primitive_index<u32(frame.current.params.z)));
}

fn display_rgb(linear:vec3<f32>) -> vec3<f32> {
    let mapped = linear*(2.51*linear+0.03)/(linear*(2.43*linear+0.59)+0.14);
    return pow(clamp(mapped,vec3<f32>(0.0),vec3<f32>(1.0)),vec3<f32>(1.0/2.2));
}

fn reproject(rgb:vec3<f32>, extent:vec3<f32>, pixel:vec2<f32>, size:vec2<f32>, depth:f32) -> vec3<f32> {
    let now=frame.current;
    let old=frame.previous;
    let xy=(2.0*(pixel+0.5)/size-1.0)*vec2<f32>(size.x/size.y,-1.0);
    let direction=normalize(now.forward.xyz+now.params.y*(now.right.xyz*xy.x+now.up.xyz*xy.y));
    let delta=now.eye.xyz+depth*direction-old.eye.xyz;
    let view_z=dot(delta,old.forward.xyz);
    if (view_z<0.01) { return rgb; }
    let old_xy=vec2<f32>(dot(delta,old.right.xyz)*size.y/size.x,-dot(delta,old.up.xyz))/(old.params.y*view_z);
    let texel=(old_xy*0.5+0.5)*size-0.5;
    let corner=vec2<i32>(floor(texel));
    let expected=length(delta);
    let fraction=fract(texel);
    var total=vec3<f32>(0.0);
    var confidence=0.0;
    for (var j=0; j<4; j++) {
        let offset=vec2<i32>(j%2,j/2);
        let coord=corner+offset;
        if (all(coord>=vec2<i32>(0)) && all(coord<vec2<i32>(size))) {
            let history=textureLoad(past,coord,0);
            if (abs(history.a-expected)<max(0.025,expected*0.008)) {
                let weight=mix(1.0-fraction,fraction,vec2<f32>(offset));
                let w=weight.x*weight.y;
                total+=history.rgb*w;
                confidence+=w;
            }
        }
    }
    if (confidence<0.01) {return rgb;}
    return mix(rgb,clamp(total/confidence,rgb-extent,rgb+extent),0.72*confidence);
}

@compute @workgroup_size(8,8)
fn main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = textureDimensions(output);
    if (any(gid.xy>=dims)) { return; }
    let size = vec2<f32>(dims);
    let pixel = vec2<f32>(gid.xy);
    let a=shade((pixel+vec2<f32>(0.25,0.36))/size,size,0.0);
    let b=shade((pixel+vec2<f32>(0.75,0.64))/size,size,1.0);
    var rgb=display_rgb((a.rgb+b.rgb)*0.5);
    var depth=-1.0;
    if (min(a.a,b.a)>0.0 && abs(a.a-b.a)<max(0.03,a.a*0.012)) {
        depth=(a.a+b.a)*0.5;
        if (frame.current.params.w>0.5) {
            rgb=reproject(rgb,vec3<f32>(0.045)+0.55*abs(display_rgb(a.rgb)-display_rgb(b.rgb)),pixel,size,depth);
        }
    }
    textureStore(next_history,gid.xy,vec4<f32>(rgb,depth));
    textureStore(output,gid.xy,vec4<f32>(rgb,1.0));
}
