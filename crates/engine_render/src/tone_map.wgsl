@group(0) @binding(0) var scene: texture_2d<f32>;
@group(0) @binding(1) var<uniform> exposure: vec4<f32>;

@vertex
fn vertex(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let corners = array<vec2<f32>, 3>(vec2(-1., -1.), vec2(3., -1.), vec2(-1., 3.));
    return vec4(corners[i], 0., 1.);
}

fn display(color: vec4<f32>)->vec4<f32> {
    // Narkowicz's ACES filmic fit. An sRGB attachment applies the display transfer.
    let x = max(color.rgb, vec3(0.)) * exposure.x;
    let mapped = (x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14);
    return vec4(clamp(mapped, vec3(0.), vec3(1.)), color.a);
}


@fragment fn fragment(@builtin(position) position:vec4<f32>)->@location(0) vec4<f32> {
    return display(textureLoad(scene,vec2<i32>(position.xy),0));
}

// Filter in display-linear RGB after exposure and tone mapping. Clamp every read
// so the outermost texels and 1-pixel-wide targets also have a defined neighborhood.
fn pixel(at:vec2<i32>, last:vec2<i32>)->vec4<f32> {
    return display(textureLoad(scene,clamp(at,vec2(0),last),0));
}
fn luma(color:vec4<f32>)->f32 {
    // Include coverage so dark geometry against transparent black has an edge.
    return sqrt(dot(color.rgb,vec3(0.299,0.587,0.114)))+0.125*color.a;
}
@fragment fn fxaa(@builtin(position) position:vec4<f32>)->@location(0) vec4<f32> {
    let at=vec2<i32>(position.xy);
    let last=vec2<i32>(textureDimensions(scene))-vec2(1);
    let center=pixel(at,last);
    let m=luma(center);
    let n=luma(pixel(at+vec2(0,-1),last));
    let s=luma(pixel(at+vec2(0,1),last));
    let w=luma(pixel(at+vec2(-1,0),last));
    let e=luma(pixel(at+vec2(1,0),last));
    let lo=min(m,min(min(w,e),min(n,s)));
    let hi=max(m,max(max(w,e),max(n,s)));
    if hi-lo<max(0.03125,0.125*hi) {return center;}
    let nw=luma(pixel(at+vec2(-1,-1),last));
    let ne=luma(pixel(at+vec2(1,-1),last));
    let sw=luma(pixel(at+vec2(-1,1),last));
    let se=luma(pixel(at+vec2(1,1),last));
    let horizontal=abs(nw-2*w+sw)+2*abs(n-2*m+s)+abs(ne-2*e+se);
    let vertical=abs(nw-2*n+ne)+2*abs(w-2*m+e)+abs(sw-2*s+se);
    let across_rows=horizontal>=vertical;
    let tangent=select(vec2(0,1),vec2(1,0),across_rows);
    let axis=select(vec2(1,0),vec2(0,1),across_rows);
    let positive=select(e,s,across_rows);
    let negative=select(w,n,across_rows);
    let use_positive=abs(positive-m)>=abs(negative-m);
    let normal=select(-axis,axis,use_positive);
    let neighbor=select(negative,positive,use_positive);
    let midpoint=0.5*(neighbor+m);
    let threshold=0.25*abs(neighbor-m);
    var span=vec2<f32>(16.0);
    var ends=vec2<f32>(0.0);
    var settled=vec2<bool>(false);
    // Search the boundary halfway between adjacent texel centers. Distances
    // along the edge determine which side of a stair step covers this pixel.
    for(var i=1;i<=12;i++) {
        for(var side=0u;side<2u;side++) {
            if settled[side] {continue;}
            let p=at+tangent*select(-i,i,side==1u);
            let delta=0.5*(luma(pixel(p,last))+luma(pixel(p+normal,last)))-midpoint;
            if abs(delta)>=threshold {
                span[side]=f32(i);
                ends[side]=delta;
                settled[side]=true;
            }
        }
        if all(settled) {break;}
    }
    let side=select(1u,0u,span.x<=span.y);
    var edge=0.0;
    if settled[side] && (ends[side]<0.0)!=(m<midpoint) {
        edge=0.5-span[side]/(span.x+span.y);
    }
    let average=(2*(w+e+n+s)+nw+ne+sw+se)/12.0;
    let subpixel=smoothstep(0.0,1.0,abs(average-m)/(hi-lo));
    let offset=max(edge,0.5*subpixel*subpixel);
    return mix(center,pixel(at+normal,last),offset);
}
