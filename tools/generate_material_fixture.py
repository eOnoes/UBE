"""Original procedural glTF material acceptance fixtures; no third-party media."""
import copy,io,json,struct
from pathlib import Path
from PIL import Image
CASES=['white','tint','untextured','opaque-alpha','mask','blend','blend-reversed','front','double-back','single-back','dark','emissive','uv0','uv1','repeat','clamp','mirror','nearest','linear','occluded','sharing']

def generate(repo):
    root=repo/'assets/test/generated/materials';root.mkdir(parents=True,exist_ok=True)
    for case in CASES:
        binary=bytearray();views=[];accessors=[]
        def blob(data):
            binary.extend(b'\0'*(-len(binary)%4));i=len(views);views.append({'buffer':0,'byteOffset':len(binary),'byteLength':len(data)});binary.extend(data);return i
        def floats(values,width):
            flat=[x for v in values for x in v];i=len(accessors);a={'bufferView':blob(struct.pack('<'+'f'*len(flat),*flat)),'componentType':5126,'count':len(values),'type':{2:'VEC2',3:'VEC3'}[width]}
            if width==3:a.update(min=[min(v[j] for v in values) for j in range(3)],max=[max(v[j] for v in values) for j in range(3)])
            accessors.append(a);return i
        def image(pixels,size):
            im=Image.new('RGBA',size);im.putdata(pixels);b=io.BytesIO();im.save(b,format='PNG');return {'bufferView':blob(b.getvalue()),'mimeType':'image/png'}
        pattern=[(255,0,0,255),(0,0,255,255)]*2
        alpha=[(255,255,255,64),(255,255,255,255)]*2
        if case=='emissive':pattern=[(0,255,0,255),(255,0,0,255)]*2
        if case=='sharing':pattern=[(255,0,0,255) if x<64 else (0,0,255,255) for y in range(128) for x in range(128)]
        images=[image(pattern,(128,128) if case=='sharing' else (2,2)),image(alpha,(2,2))]
        samplers=[{'magFilter':9728,'minFilter':9728,'wrapS':{'clamp':33071,'mirror':33648}.get(case,10497),'wrapT':10497}]
        if case=='linear':samplers[0].update(magFilter=9729,minFilter=9729)
        materials=[{'pbrMetallicRoughness':{'baseColorFactor':[1,1,1,1]}}]
        m=materials[0];p=m['pbrMetallicRoughness'];quads=[(0,0,False)]
        if case=='tint':p['baseColorFactor']=[1,.05,.05,1]
        if case in ['untextured','front','double-back','single-back']:p['baseColorFactor']=[0,1,0,1]
        if case in ['dark','emissive']:p['baseColorFactor']=[0,0,0,1]
        if case=='emissive':m.update(emissiveFactor=[1,1,1],emissiveTexture={'index':0,'texCoord':1})
        if case in ['opaque-alpha','mask']:p['baseColorTexture']={'index':1};m['alphaMode']='MASK' if case=='mask' else 'OPAQUE'
        if case in ['uv0','uv1','repeat','clamp','mirror','nearest','linear','sharing']:
            p['baseColorTexture']={'index':0,'texCoord':1 if case=='uv1' else 0}
        if case in ['double-back','single-back']:quads=[(0,0,True)];m['doubleSided']=case=='double-back'
        if case in ['blend','blend-reversed','occluded']:
            materials=[{'pbrMetallicRoughness':{'baseColorFactor':[1,0,0,.5]},'alphaMode':'BLEND'},{'pbrMetallicRoughness':{'baseColorFactor':[0,0,1,.5]},'alphaMode':'BLEND'}]
            quads=[(0,.4,False),(1,-.4,False)]
            if case=='blend-reversed':quads.reverse()
            if case=='occluded':materials.append({'pbrMetallicRoughness':{'baseColorFactor':[0,1,0,1]}});quads.append((2,.7,False))
        if case=='sharing':
            m['emissiveTexture']={'index':0};materials.append(copy.deepcopy(m));materials[1]['pbrMetallicRoughness']['baseColorFactor']=[.5,1,1,1];quads=[(0,0,False),(1,-.2,False)]
        primitives=[]
        for material,z,back in quads:
            positions=[[-1,-1,z],[1,-1,z],[1,1,z],[-1,1,z]];uv=[[0,1],[1,1],[1,0],[0,0]]
            if case in ['repeat','clamp','mirror']:uv=[[1.75 if case=='mirror' else 1.25,.5]]*4
            if case in ['nearest','linear']:uv=[[.5,.5]]*4
            attributes={'POSITION':floats(positions,3),'NORMAL':floats([[0,0,-1 if back else 1]]*4,3)}
            if any('Texture' in key for mat in materials for key in list(mat)+list(mat.get('pbrMetallicRoughness',{}))):
                attributes.update(TEXCOORD_0=floats(uv,2),TEXCOORD_1=floats([[1-u,v] for u,v in uv],2))
            ids=[0,2,1,0,3,2] if back else [0,1,2,0,2,3];i=len(accessors);accessors.append({'bufferView':blob(struct.pack('<6H',*ids)),'componentType':5123,'count':6,'type':'SCALAR'})
            primitives.append({'attributes':attributes,'indices':i,'material':material})
        doc={'asset':{'version':'2.0','generator':'UBE original material acceptance quads'},'scene':0,'scenes':[{'nodes':[0]}],'nodes':[{'mesh':0}],'meshes':[{'primitives':primitives}],'materials':materials,'textures':[{'source':0,'sampler':0},{'source':1,'sampler':0}],'samplers':samplers,'images':images,'bufferViews':views,'accessors':accessors,'buffers':[{'byteLength':len(binary)}]}
        encoded=json.dumps(doc,separators=(',',':')).encode();encoded+=b' '*(-len(encoded)%4);binary.extend(b'\0'*(-len(binary)%4))
        (root/(case+'.glb')).write_bytes(struct.pack('<III',0x46546c67,2,28+len(encoded)+len(binary))+struct.pack('<II',len(encoded),0x4e4f534a)+encoded+struct.pack('<II',len(binary),0x004e4942)+binary)
    return root
if __name__=='__main__':print(generate(Path(__file__).resolve().parent.parent))
