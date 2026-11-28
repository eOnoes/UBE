"""Original quads and white images for typed-resource ownership acceptance."""
import copy,json,struct,shutil,subprocess
from pathlib import Path
from PIL import Image

def generate(root,cli):
    root.mkdir(parents=True,exist_ok=True)
    Image.new('RGBA',(128,128),(255,255,255,255)).save(root/'shared.png')
    shutil.copy2(root/'shared.png',root/'linear.png')
    binary=bytearray();views=[];accessors=[]
    def add(values,width,kind):
        flat=[x for v in values for x in v] if width>1 else values
        binary.extend(b'\0'*(-len(binary)%4));views.append({'buffer':0,'byteOffset':len(binary),'byteLength':len(flat)*(4 if kind==5126 else 2)})
        binary.extend(struct.pack('<'+('f' if kind==5126 else 'H')*len(flat),*flat));a={'bufferView':len(views)-1,'componentType':kind,'count':len(values),'type':{1:'SCALAR',2:'VEC2',3:'VEC3'}[width]}
        if width==3:a.update(min=[min(v[j] for v in values) for j in range(3)],max=[max(v[j] for v in values) for j in range(3)])
        accessors.append(a);return len(accessors)-1
    attrs={'POSITION':add([[-.7,-.7,0],[.7,-.7,0],[.7,.7,0],[-.7,.7,0]],3,5126),'NORMAL':add([[0,0,1]]*4,3,5126),'TEXCOORD_0':add([[0,1],[1,1],[1,0],[0,0]],2,5126)}
    index=add([0,1,2,0,2,3],1,5123)
    doc={'asset':{'version':'2.0','generator':'UBE original resource ownership acceptance'},'scene':0,'scenes':[{'nodes':[0]}],'nodes':[{'mesh':0}],'meshes':[{'primitives':[{'attributes':attrs,'indices':index,'material':0}]}],'materials':[{'pbrMetallicRoughness':{'baseColorFactor':[1,.1,.1,1],'baseColorTexture':{'index':0}},'emissiveTexture':{'index':0}}],'images':[{'uri':'shared.png'}],'textures':[{'source':0}],'buffers':[{'byteLength':len(binary)}],'bufferViews':views,'accessors':accessors}
    encoded=json.dumps(doc,separators=(',',':')).encode();encoded+=b' '*(-len(encoded)%4);binary.extend(b'\0'*(-len(binary)%4))
    data=struct.pack('<III',0x46546c67,2,28+len(encoded)+len(binary))+struct.pack('<II',len(encoded),0x4e4f534a)+encoded+struct.pack('<II',len(binary),0x004e4942)+binary
    for name in ['a.glb','b.glb']:(root/name).write_bytes(data)
    material={'version':1,'base_color_factor':[.1,1,.1,1],'base_color_texture':{'asset':{'path':'shared.png'}},'emissive_texture':{'asset':{'path':'shared.png'}}}
    (root/'green.material.json').write_text(json.dumps(material),encoding='utf-8')
    uv=copy.deepcopy(material);uv['base_color_texture']['tex_coord']=1;uv['emissive_texture']['tex_coord']=1
    (root/'uv.material.json').write_text(json.dumps(uv),encoding='utf-8')
    (root/'bad.material.json').write_text(json.dumps({'version':1,'base_color_texture':{'asset':{'path':'../escape.png'}}}),encoding='utf-8')
    subprocess.run([str(cli),'new-meta','--root',str(root)],check=True,capture_output=True)
    meta=json.loads((root/'linear.png.meta').read_text());meta['settings']['color_space']='linear';(root/'linear.png.meta').write_text(json.dumps(meta),encoding='utf-8')
    identity=json.loads((root/'shared.png.meta').read_text())['id']
    material['base_color_texture']['asset']={'id':identity,'path':'wrong-but-valid-hint.png'}
    (root/'green.material.json').write_text(json.dumps(material),encoding='utf-8')
    return root
