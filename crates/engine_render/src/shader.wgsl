struct Camera {
    view_projection: mat4x4<f32>,
    eye: vec3<f32>,
    diffuse_bands: u32,
};

@group(0) @binding(0)
var<uniform> camera: Camera;
struct Lighting {
    toward_sun: vec4<f32>, sunlight: vec4<f32>, sky: vec4<f32>, ground: vec4<f32>,
    fog_density: vec4<f32>, eye_falloff: vec4<f32>, counts: vec4<u32>,
};
struct SunShadow { clip: mat4x4<f32>, receiver_end:vec4<f32>, slope_u:vec4<f32>, slope_v:vec4<f32>, params:vec4<f32> };
@group(0) @binding(3) var<uniform> sun_views: array<SunShadow,4>;
@group(0) @binding(7) var flashlight_depth: texture_depth_2d;
@group(0) @binding(6) var<uniform> caster_clip: mat4x4<f32>;
@group(0) @binding(4) var sun_depth: texture_depth_2d_array;
@group(0) @binding(5) var sun_compare: sampler_comparison;

struct LocalLight {
    position_range: vec4<f32>, color: vec4<f32>, forward_outer: vec4<f32>, inner_spot: vec4<f32>,
};
@group(0) @binding(1) var<uniform> lighting: Lighting;
@group(0) @binding(2) var<storage, read> lights: array<LocalLight>;

@group(1) @binding(0)
var base_color_texture: texture_2d<f32>;
@group(1) @binding(1)
var base_color_sampler: sampler;
@group(1) @binding(2) var emissive_texture: texture_2d<f32>;
@group(1) @binding(3) var emissive_sampler: sampler;
@group(1) @binding(4) var mr_texture: texture_2d<f32>;
@group(1) @binding(5) var mr_sampler: sampler;
@group(1) @binding(6) var normal_texture: texture_2d<f32>;
@group(1) @binding(7) var normal_sampler: sampler;
@group(1) @binding(8) var occlusion_texture: texture_2d<f32>;
@group(1) @binding(9) var occlusion_sampler: sampler;
struct Material { base: vec4<f32>, emissive_cutoff: vec4<f32>, flags: vec4<u32>, surface: vec4<f32>, map_uv: vec4<u32> };
@group(1) @binding(10) var<uniform> material: Material;

struct VertexInput {
    @location(0) position: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) uvs: vec4<f32>,
    @location(3) color: vec4<f32>,
    @location(4) tangent: vec4<f32>,
    @location(5) tangent_1: vec4<f32>,
    @location(6) model_0:vec4<f32>, @location(7) model_1:vec4<f32>, @location(8) model_2:vec4<f32>, @location(9) model_3:vec4<f32>,
    @location(10) normal_0:vec4<f32>, @location(11) normal_1:vec4<f32>, @location(12) normal_2:vec4<f32>, @location(13) normal_3:vec4<f32>,
};

struct VertexOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) normal: vec3<f32>,
    @location(1) tex_coord: vec2<f32>,
    @location(2) tex_coord_1: vec2<f32>,
    @location(3) @interpolate(flat) coverage: f32,
    @location(4) world_position: vec3<f32>,
    @location(5) tangent: vec4<f32>,
    @location(6) @interpolate(flat) draw_id: u32,
    @location(7) color: vec4<f32>,
};

fn transform_vertex(input: VertexInput, position: vec3<f32>, surface_normal: vec3<f32>, tangent: vec4<f32>) -> VertexOutput {
    var output: VertexOutput;
    let model=mat4x4<f32>(input.model_0,input.model_1,input.model_2,input.model_3);
    let normal=mat4x4<f32>(input.normal_0,input.normal_1,input.normal_2,input.normal_3);
    let world_position = model * vec4<f32>(position, 1.0);
    output.world_position = world_position.xyz;
    output.position = camera.view_projection * world_position;
    output.coverage = input.normal_3.w;
    output.draw_id = u32(input.normal_0.w) | (u32(input.normal_1.w) << 16u);
    output.normal = normalize((normal * vec4<f32>(surface_normal, 0.0)).xyz);
    output.tangent = vec4(0.0);
    if material.map_uv.w != 0u {
        let linear = mat3x3<f32>(model[0].xyz, model[1].xyz, model[2].xyz);
        let vector = linear * tangent.xyz;
        let perpendicular = vector - output.normal * dot(output.normal, vector);
        if dot(perpendicular, perpendicular) > 1e-12 {
            output.tangent = vec4(normalize(perpendicular), tangent.w * sign(determinant(linear)));
        }
    }
    output.tex_coord = input.uvs.xy;
    output.tex_coord_1 = input.uvs.zw;
    output.color = input.color;
    return output;
}

@vertex
fn vs_main(input: VertexInput) -> VertexOutput {
    let tangent = select(input.tangent, input.tangent_1, material.map_uv.y == 1u);
    return transform_vertex(input, input.position, input.normal, tangent);
}

@group(2) @binding(0) var<uniform> joints: array<mat4x4<f32>, 128>;
@vertex
fn vs_skin(input: VertexInput, @location(14) indices: vec4<u32>, @location(15) weights: vec4<f32>) -> VertexOutput {
    let skin = joints[indices.x] * weights.x + joints[indices.y] * weights.y
             + joints[indices.z] * weights.z + joints[indices.w] * weights.w;
    // Cofactors give the inverse-transpose direction even with nonuniform scaling.
    let a = skin[0].xyz; let b = skin[1].xyz; let c = skin[2].xyz;
    let cofactor = mat3x3<f32>(cross(b,c), cross(c,a), cross(a,b));
    let direction = cofactor * input.normal * select(1.0, -1.0, dot(a,cross(b,c)) < 0.0);
    let n = select(input.normal, direction, dot(direction,direction) > 1e-20);
    let tangent = select(input.tangent, input.tangent_1, material.map_uv.y == 1u);
    let skinned_tangent = vec4(mat3x3<f32>(a,b,c) * tangent.xyz, tangent.w * sign(dot(a,cross(b,c))));
    return transform_vertex(input, (skin * vec4<f32>(input.position, 1.0)).xyz, n, skinned_tangent);
}

struct CasterVertex { @builtin(position) clip:vec4<f32>, @location(0) uv:vec2<f32>, @location(1) alpha:f32 };
fn caster_vertex(input:VertexInput, local:vec4<f32>) -> CasterVertex {
    let world=mat4x4<f32>(input.model_0,input.model_1,input.model_2,input.model_3)*local;
    return CasterVertex(caster_clip*world,select(input.uvs.xy,input.uvs.zw,material.flags.y==1u),input.color.a);
}
@vertex fn vs_shadow(input:VertexInput)->CasterVertex {
    return caster_vertex(input,vec4(input.position,1.0));
}
@vertex fn vs_shadow_skin(input:VertexInput,@location(14) indices:vec4<u32>,@location(15) weights:vec4<f32>)->CasterVertex {
    let skin=joints[indices.x]*weights.x+joints[indices.y]*weights.y+joints[indices.z]*weights.z+joints[indices.w]*weights.w;
    return caster_vertex(input,skin*vec4(input.position,1.0));
}
@fragment fn fs_shadow(vertex:CasterVertex) {
    if material.flags.x==1u && textureSample(base_color_texture,base_color_sampler,vertex.uv).a * material.base.a * vertex.alpha < material.emissive_cutoff.a {discard;}
}
fn layer_visibility(index:u32,world:vec3<f32>,surface_normal:vec3<f32>,plane:vec3<f32>,toward:vec3<f32>)->f32 {
    let sun_shadow=sun_views[index];
    let offset=surface_normal*sun_shadow.params.y*(1.0-clamp(dot(surface_normal,toward),0.0,1.0));
    let ndc=(sun_shadow.clip*vec4(world+offset,1.0)).xyz;
    let uv=ndc.xy*vec2(0.5,-0.5)+vec2(0.5);
    if any(uv<vec2(0.0)) || any(uv>vec2(1.0)) || ndc.z<0.0 || ndc.z>1.0 {return 1.0;}
    let dimensions=vec2<f32>(textureDimensions(sun_depth));
    let texel=1.0/dimensions;
    // Integrate a three-texel box continuously across texel boundaries.
    // Interior texels have unit weight; entering and exiting texels share one.
    let grid=uv*dimensions-0.5;
    let center=(floor(grid)+0.5)*texel;
    let fraction=fract(grid);
    // Compare each depth texel at its own position on the receiving triangle.
    let incidence=dot(plane,toward);
    var slope=vec2(0.0);
    if abs(incidence)>1e-5 {
        slope=vec2(dot(plane,sun_shadow.slope_u.xyz),dot(plane,sun_shadow.slope_v.xyz))/incidence;
    }
    var visibility=0.0;
    let wx=vec4(1.0-fraction.x,1.0,1.0,fraction.x);
    let wy=vec4(1.0-fraction.y,1.0,1.0,fraction.y);
    for(var y=0u;y<4u;y++){for(var x=0u;x<4u;x++){
        let tap=center+(vec2<f32>(f32(x),f32(y))-1.0)*texel;
        let reference=ndc.z+dot(slope,tap-uv)-sun_shadow.params.x;
        let visible=textureSampleCompareLevel(sun_depth,sun_compare,tap,i32(index),reference);
        visibility+=visible*wx[x]*wy[y];
    }}
    return visibility/9.0;
}

fn sunlight_visibility(world:vec3<f32>,surface_normal:vec3<f32>,plane:vec3<f32>,toward:vec3<f32>)->f32 {
    for (var index=0u; index<3u; index++) {
        let view=sun_views[index];
        if view.params.w==0.0 { break; }
        let remaining=-dot(vec4(world,1.0),view.receiver_end);
        if remaining <= 0.0 { continue; }
        let current=layer_visibility(index,world,surface_normal,plane,toward);
        let fade=remaining*view.params.z;
        if fade>=1.0 { return current; }
        var next=1.0;
        if index+1u<3u && sun_views[index+1u].params.w!=0.0 {
            next=layer_visibility(index+1u,world,surface_normal,plane,toward);
        }
        return mix(next,current,fade);
    }
    return 1.0;
}
fn flashlight_visibility(world:vec3<f32>, normal:vec3<f32>, plane:vec3<f32>, toward:vec3<f32>) -> f32 {
    let view = sun_views[3];
    if view.params.w == 0.0 { return 1.0; }
    let receiver = world + normal * view.params.y * (1.0-clamp(dot(normal,toward),0.0,1.0));
    let clip = view.clip * vec4(receiver,1.0);
    if clip.w <= 0.0 { return 1.0; }
    let ndc = clip.xyz / clip.w;
    let uv = ndc.xy * vec2(0.5,-0.5) + vec2(0.5);
    if any(uv<vec2(0.0)) || any(uv>vec2(1.0)) || ndc.z<0.0 || ndc.z>1.0 {return 1.0;}
    let texel = 1.0/vec2<f32>(textureDimensions(flashlight_depth));
    let center = (floor(uv/texel)+0.5)*texel;
    let plane_distance = dot(plane,receiver-view.receiver_end.xyz);
    var slope=vec2(0.0);
    if abs(plane_distance)>1e-6 {
        slope=vec2(dot(plane,view.slope_u.xyz),dot(plane,view.slope_v.xyz))/plane_distance;
    }
    let depth_bias = view.params.x * view.params.z / (clip.w*clip.w);
    var visibility=0.0;
    for(var y=-1;y<=1;y++){for(var x=-1;x<=1;x++){
        let tap=center+vec2<f32>(f32(x),f32(y))*texel;
        visibility+=textureSampleCompareLevel(flashlight_depth,sun_compare,tap,ndc.z+dot(slope,tap-uv)-depth_bias);
    }}
    return visibility/9.0;
}
// GGX with height-correlated Smith visibility and Schlick Fresnel. The light
// intensity unit is irradiance / pi, so the Lambert and GGX terms share a pi factor.
fn direct_light(n: vec3<f32>, v: vec3<f32>, l: vec3<f32>, base: vec3<f32>, metal: f32, alpha2: f32) -> vec3<f32> {
    let nl = dot(n,l);
    if nl <= 0.0 { return vec3(0.0); }
    let nv = max(dot(n,v), 1e-5);
    let sum = l+v;
    let half = sum * inverseSqrt(max(dot(sum,sum), 1e-12));
    let nh = clamp(dot(n,half), 0.0, 1.0);
    let vh = clamp(dot(v,half), 0.0, 1.0);
    let f0 = mix(vec3(0.04),base,metal);
    let grazing = pow(1.0-vh, 5.0);
    let fresnel = f0 + (1.0-f0) * grazing;
    let denom = (1.0-nh)*(1.0+nh) + nh*nh*alpha2;
    let distribution = alpha2 / (denom*denom);
    let visibility = 0.5 / max(nl*sqrt(nv*nv*(1.0-alpha2)+alpha2) + nv*sqrt(nl*nl*(1.0-alpha2)+alpha2),1e-8);
    let dielectric_fresnel = 0.04 + 0.96*grazing;
    let diffuse = (1.0-metal)*(1.0-dielectric_fresnel)*base;
    let specular = fresnel*distribution*visibility;
    if camera.diffuse_bands >= 2u {
        let intervals = f32(camera.diffuse_bands - 1u);
        let band = floor(clamp(nl, 0.0, 1.0) * intervals + 0.5) / intervals;
        return band * diffuse + nl * specular;
    }
    return nl * (diffuse + specular);
}

fn apply_coverage(input: VertexOutput, alpha: f32, center_cutoff: bool) {
    if center_cutoff && material.flags.x == 1u && alpha < material.emissive_cutoff.a { discard; }
    if input.coverage < 1.0 {
        let bayer = array<u32, 16>(0,8,2,10,12,4,14,6,3,11,1,9,15,7,13,5);
        let xy = vec2<u32>(input.position.xy) % vec2<u32>(4);
        if input.coverage * 16.0 < f32(bayer[xy.y * 4u + xy.x]) + 0.5 { discard; }
    }
}

@fragment fn fs_pick(input: VertexOutput) -> @location(0) u32 {
    let uv = select(input.tex_coord, input.tex_coord_1, material.flags.y == 1u);
    let alpha = textureSample(base_color_texture, base_color_sampler, uv).a * material.base.a * input.color.a;
    apply_coverage(input, alpha, true);
    if material.flags.x == 2u && alpha <= 0.0 { discard; }
    return input.draw_id;
}

fn shade_surface(input: VertexOutput, front: bool, center_cutoff:bool) -> vec4<f32> {
    var receiver_plane=input.normal;
    if sun_views[0].params.w!=0.0 || sun_views[3].params.w!=0.0 {
        let plane=cross(dpdx(input.world_position),dpdy(input.world_position));
        if dot(plane,plane)>1e-24 {receiver_plane=normalize(plane);}
    }
    let base_uv = select(input.tex_coord, input.tex_coord_1, material.flags.y == 1u);
    let emissive_uv = select(input.tex_coord, input.tex_coord_1, material.flags.z == 1u);
    let base = textureSample(base_color_texture, base_color_sampler, base_uv) * material.base * input.color;
    var mr = vec4(1.0);
    if material.map_uv.x < 2u {
        mr = textureSample(mr_texture, mr_sampler, select(input.tex_coord, input.tex_coord_1, material.map_uv.x == 1u));
    }
    var ao = 1.0;
    if material.map_uv.z < 2u {
        ao = textureSample(occlusion_texture, occlusion_sampler, select(input.tex_coord, input.tex_coord_1, material.map_uv.z == 1u)).r;
    }
    var normal = normalize(input.normal);
    if material.map_uv.w != 0u {
        let uv = select(input.tex_coord, input.tex_coord_1, material.map_uv.y == 1u);
        var sample_normal = textureSample(normal_texture, normal_sampler, uv).xyz * 2.0 - 1.0;
        if material.map_uv.w == 2u {
            sample_normal.z = sqrt(max(1.0 - dot(sample_normal.xy, sample_normal.xy), 0.0));
        }
        sample_normal = vec3(sample_normal.xy * material.surface.z, sample_normal.z);
        // Legacy cooked meshes and uncooked glTF can lack a stored frame.
        // Compute derivatives in uniform flow before selecting the per-pixel basis.
        let px = dpdx(input.world_position);
        let py = dpdy(input.world_position);
        let ux = dpdx(uv);
        let uy = dpdy(uv);
        var vector = input.tangent.xyz;
        var handedness = input.tangent.w;
        if abs(handedness) < 0.5 {
            let orientation = sign(ux.x * uy.y - uy.x * ux.y);
            vector = (px * uy.y - py * ux.y) * orientation;
            let bitangent = (py * ux.x - px * uy.x) * orientation;
            handedness = sign(dot(cross(normal, vector), bitangent));
        }
        let projected = vector - normal * dot(normal, vector);
        if abs(handedness) > 0.5 && dot(projected, projected) > 1e-24 && dot(sample_normal,sample_normal) > 1e-12 {
            let t = normalize(projected);
            let b = sign(handedness) * cross(normal, t);
            normal = normalize(mat3x3<f32>(t,b,normal) * sample_normal);
        }
    }
    let emissive = textureSample(emissive_texture, emissive_sampler, emissive_uv).rgb * material.emissive_cutoff.rgb;
    apply_coverage(input, base.a, center_cutoff);
    normal *= select(1.0, -1.0, material.flags.w != 0u && !front);
    let eye_delta = camera.eye.xyz - input.world_position;
    let view_dir = eye_delta * inverseSqrt(max(dot(eye_delta,eye_delta), 1e-12));
    let metal = material.surface.x * mr.b;
    let perceptual_roughness = material.surface.y * mr.g;
    let roughness = max(0.045,perceptual_roughness);
    let alpha = roughness * roughness;
    let alpha2 = alpha*alpha;
    // A low-frequency environment uses the normal for diffuse and the reflected
    // view for smooth metals. Rough metal broadens toward hemisphere lighting.
    let sky_axis = mix(normal.y, reflect(-view_dir,normal).y, metal*(1.0-perceptual_roughness));
    var color = base.rgb * mix(lighting.ground.rgb, lighting.sky.rgb, sky_axis * 0.5 + 0.5)
              * mix(1.0, ao, material.surface.w) + emissive;
    let toward_sun=normalize(lighting.toward_sun.xyz);
    let geometric=normalize(input.normal) * select(1.0,-1.0,material.flags.w != 0u && !front);
    color += sunlight_visibility(input.world_position,geometric,receiver_plane,toward_sun) * lighting.sunlight.rgb * direct_light(normal,view_dir,toward_sun,base.rgb,metal,alpha2);
    for (var i = 0u; i < lighting.counts.x; i++) {
        let light = lights[i];
        let delta = light.position_range.xyz - input.world_position;
        let d2 = dot(delta, delta);
        let range2 = light.position_range.w * light.position_range.w;
        if d2 >= range2 { continue; }
        let toward_light = delta * inverseSqrt(max(d2, 1e-10));
        let edge = 1.0 - d2 / range2;
        var weight = edge * edge / max(d2, 1.0);
        if light.inner_spot.x >= 0.0 {
            let delta_direction = -toward_light - light.forward_outer.xyz;
            let chord2 = dot(delta_direction, delta_direction);
            let inner = light.inner_spot.x;
            let outer = light.forward_outer.w;
            if chord2 > inner {
                if chord2 >= outer { continue; }
                let t = (outer - chord2) / (outer - inner);
                weight *= t*t*(3.0-2.0*t);
            }
        }
        if i==0u && lighting.counts.y==1u {
            weight *= flashlight_visibility(input.world_position,geometric,receiver_plane,toward_light);
        }
        color += weight * light.color.rgb * direct_light(normal, view_dir, toward_light, base.rgb, metal, alpha2);
    }
    if lighting.fog_density.w > 0.0 {
        let eye = lighting.eye_falloff.xyz;
        let height = max(0.0, (eye.y + input.world_position.y) * 0.5);
        let density = lighting.fog_density.w * exp(-height * lighting.eye_falloff.w);
        let transmittance = exp(-distance(eye,input.world_position) * density);
        color = mix(lighting.fog_density.rgb, color, transmittance);
    }
    return vec4<f32>(min(color, vec3(65504.0)), select(1.0, base.a, material.flags.x == 2u));
}


@fragment fn fs_main(input:VertexOutput,@builtin(front_facing) front:bool)->@location(0) vec4<f32> {
    return shade_surface(input,front,true);
}
struct MultisampleColor { @location(0) color:vec4<f32>, @builtin(sample_mask) mask:u32 };
@fragment fn fs_msaa4(input:VertexOutput,@builtin(front_facing) front:bool)->MultisampleColor {
    var mask=15u;
    // Evaluate the authored alpha cutoff at the standard DX12 four-sample
    // positions. Lighting stays at pixel frequency; hardware intersects this
    // mask with triangle coverage and depth for each sample.
    if material.flags.x==1u {
        let uv=select(input.tex_coord,input.tex_coord_1,material.flags.y==1u);
        let dx=dpdx(uv);
        let dy=dpdy(uv);
        let alpha_gradient=vec2(dpdx(input.color.a),dpdy(input.color.a));
        let positions=array<vec2<f32>,4>(vec2(-0.125,-0.375),vec2(0.375,-0.125),vec2(-0.375,0.125),vec2(0.125,0.375));
        mask=0u;
        for(var i=0u;i<4u;i++) {
            let sample_uv=uv+positions[i].x*dx+positions[i].y*dy;
            let alpha=textureSampleGrad(base_color_texture,base_color_sampler,sample_uv,dx,dy).a*material.base.a*(input.color.a+dot(positions[i],alpha_gradient));
            if alpha>=material.emissive_cutoff.a {mask|=1u<<i;}
        }
    }
    return MultisampleColor(shade_surface(input,front,false),mask);
}
struct SkyVertex { @builtin(position) clip:vec4<f32>, @location(0) ray:vec3<f32> };

@vertex fn vs_sky(@builtin(vertex_index) index:u32) -> SkyVertex {
    let corners=array<vec2<f32>,3>(vec2(-1.0,-1.0),vec2(3.0,-1.0),vec2(-1.0,3.0));
    let xy=corners[index];
    // Projection rows contain the camera axes scaled by its focal lengths.
    // Their xyz components are invariant under camera translation.
    let rows=transpose(camera.view_projection);
    let right=rows[0].xyz;
    let up=rows[1].xyz;
    let ray=rows[3].xyz+right*(xy.x/dot(right,right))+up*(xy.y/dot(up,up));
    return SkyVertex(vec4(xy,1.0,1.0),ray);
}
@fragment fn fs_sky(vertex:SkyVertex) -> @location(0) vec4<f32> {
    let ray=normalize(vertex.ray);
    let pole=select(lighting.ground.rgb,lighting.sky.rgb,ray.y>=0.0);
    let gradient=mix(lighting.fog_density.rgb,pole,smoothstep(0.0,0.85,abs(ray.y)));
    // Angular chord length retains precision on the edge of the half-degree disc.
    let chord=length(ray-normalize(lighting.toward_sun.xyz));
    let edge=max(fwidth(chord)*0.5,1e-6);
    let disc=1.0-smoothstep(0.00465-edge,0.00465+edge,chord);
    let horizon_width=max(fwidth(ray.y),1e-6);
    let horizon=smoothstep(-horizon_width,horizon_width,ray.y);
    return vec4(min(gradient+lighting.sunlight.rgb*(disc*horizon),vec3(65504.0)),1.0);
}
