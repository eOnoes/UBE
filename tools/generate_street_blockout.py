"""Generate matching visible GLB geometry and colliders for a generic movement course.
Original procedural content; distributed under the repository MIT license.
"""
import io, json, math, struct
from pathlib import Path
from PIL import Image

def generate():
    # centre, half extents, colour index, Z rotation in radians
    boxes=[([0,-.1,0],[9,.1,12],0,0)]
    for front,back,height in [(3.2,2.2,.2),(2.2,1.2,.4),(1.2,-1.2,.6),(-1.2,-2.2,.4),(-2.2,-3.2,.2)]:
        boxes.append(([0,height/2,(front+back)/2],[1,height/2,(front-back)/2],1,0))
    boxes.append(([3,.25,1],[.6,.25,1],3,0))
    for degrees,z in [(30,2),(60,-4)]:
        a=math.radians(degrees)
        boxes.append(([-6+2*math.cos(a)+.1*math.sin(a),2*math.sin(a)-.1*math.cos(a),z],[2,.1,1.2],2,a))
    faces=[((1,0,0),[(1,-1,-1),(1,1,-1),(1,1,1),(1,-1,1)]),((-1,0,0),[(-1,-1,1),(-1,1,1),(-1,1,-1),(-1,-1,-1)]),((0,1,0),[(-1,1,-1),(-1,1,1),(1,1,1),(1,1,-1)]),((0,-1,0),[(-1,-1,1),(-1,-1,-1),(1,-1,-1),(1,-1,1)]),((0,0,1),[(-1,-1,1),(1,-1,1),(1,1,1),(-1,1,1)]),((0,0,-1),[(1,-1,-1),(-1,-1,-1),(-1,1,-1),(1,1,-1)])]
    positions=[];normals=[];uv=[];indices=[]
    for center,half,colour,angle in boxes:
        c,s=math.cos(angle),math.sin(angle)
        for normal,corners in faces:
            start=len(positions)//3
            for corner in corners:
                x,y,z=[a*b for a,b in zip(corner,half)]
                positions.extend([center[0]+x*c-y*s,center[1]+x*s+y*c,center[2]+z])
                normals.extend([normal[0]*c-normal[1]*s,normal[0]*s+normal[1]*c,normal[2]])
                uv.extend([(colour+.5)/4,.5])
            indices.extend(start+i for i in (0,1,2,0,2,3))
    atlas=Image.new('RGBA',(4,1));atlas.putdata([(65,68,72,255),(210,170,75,255),(85,160,110,255),(175,80,70,255)])
    png=io.BytesIO();atlas.save(png,format='PNG')
    parts=[struct.pack('<'+'f'*len(positions),*positions),struct.pack('<'+'f'*len(normals),*normals),struct.pack('<'+'f'*len(uv),*uv),struct.pack('<'+'H'*len(indices),*indices),png.getvalue()]
    binary=b'';views=[]
    for part in parts:
        binary+=b'\0'*((-len(binary))%4);views.append({'buffer':0,'byteOffset':len(binary),'byteLength':len(part)});binary+=part
    doc={'asset':{'version':'2.0','generator':'UBE procedural movement course'},'scene':0,'scenes':[{'nodes':[0]}],'nodes':[{'mesh':0}],'buffers':[{'byteLength':len(binary)}],'bufferViews':views,'accessors':[{'bufferView':0,'componentType':5126,'count':len(positions)//3,'type':'VEC3','min':[min(positions[i::3]) for i in range(3)],'max':[max(positions[i::3]) for i in range(3)]},{'bufferView':1,'componentType':5126,'count':len(normals)//3,'type':'VEC3'},{'bufferView':2,'componentType':5126,'count':len(uv)//2,'type':'VEC2'},{'bufferView':3,'componentType':5123,'count':len(indices),'type':'SCALAR'}],'images':[{'bufferView':4,'mimeType':'image/png'}],'textures':[{'source':0}],'materials':[{'pbrMetallicRoughness':{'baseColorTexture':{'index':0}}}],'meshes':[{'primitives':[{'attributes':{'POSITION':0,'NORMAL':1,'TEXCOORD_0':2},'indices':3,'material':0}]}]}
    encoded=json.dumps(doc,separators=(',',':')).encode();encoded+=b' '*((-len(encoded))%4);binary+=b'\0'*((-len(binary))%4)
    target=Path('assets/models/StreetBlockout.glb');target.write_bytes(struct.pack('<III',0x46546c67,2,12+8+len(encoded)+8+len(binary))+struct.pack('<II',len(encoded),0x4e4f534a)+encoded+struct.pack('<II',len(binary),0x004e4942)+binary)
    def transform(center,angle):return {'translation':center,'rotation':[0,0,math.sin(angle/2),math.cos(angle/2)],'scale':1}
    entities=[{'id':0,'parent':None,'transform':transform([0,0,0],0),'model':'assets/models/StreetBlockout.glb'}]
    for n,(center,half,_,angle) in enumerate(boxes,1):entities.append({'id':n,'parent':None,'transform':transform(center,angle),'model':None,'collider':{'half_extents':half}})
    Path('assets/scenes/street-blockout.scene.json').write_text(json.dumps({'version':1,'entities':entities},indent=2)+'\n',encoding='utf-8')
    print(f'Generated {target}: {len(boxes)} matching visible/collision boxes')

if __name__=='__main__':generate()
