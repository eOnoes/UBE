"""Generate a tiny-geometry GLB with an intentionally oversized texture."""
import io,json,struct
from pathlib import Path
from PIL import Image

def generate(path:Path):
    png=io.BytesIO();Image.new('RGBA',(8200,4),(180,180,180,255)).save(png,format='PNG');image=png.getvalue()
    parts=[struct.pack('<9f',-.5,0,0,.5,0,0,0,1,0),struct.pack('<9f',*( [0,0,1]*3 )),struct.pack('<6f',0,0,1,0,.5,1),struct.pack('<3H',0,1,2)]
    views=[];binary=b''
    for data in parts+[image]:
        binary+=b'\0'*((-len(binary))%4);views.append({'buffer':0,'byteOffset':len(binary),'byteLength':len(data)});binary+=data
    doc={'asset':{'version':'2.0'},'scene':0,'scenes':[{'nodes':[0]}],'nodes':[{'mesh':0}],'buffers':[{'byteLength':len(binary)}],'bufferViews':views,'accessors':[{'bufferView':0,'componentType':5126,'count':3,'type':'VEC3','min':[-.5,0,0],'max':[.5,1,0]},{'bufferView':1,'componentType':5126,'count':3,'type':'VEC3'},{'bufferView':2,'componentType':5126,'count':3,'type':'VEC2'},{'bufferView':3,'componentType':5123,'count':3,'type':'SCALAR'}],'images':[{'bufferView':4,'mimeType':'image/png'}],'textures':[{'source':0}],'materials':[{'pbrMetallicRoughness':{'baseColorTexture':{'index':0}}}],'meshes':[{'primitives':[{'attributes':{'POSITION':0,'NORMAL':1,'TEXCOORD_0':2},'indices':3,'material':0}]}]}
    encoded=json.dumps(doc,separators=(',',':')).encode();encoded+=b' '*((-len(encoded))%4);binary+=b'\0'*((-len(binary))%4)
    total=12+8+len(encoded)+8+len(binary);path.parent.mkdir(parents=True,exist_ok=True);path.write_bytes(struct.pack('<III',0x46546c67,2,total)+struct.pack('<II',len(encoded),0x4e4f534a)+encoded+struct.pack('<II',len(binary),0x004e4942)+binary)
if __name__=='__main__':generate(Path('assets/test/generated/oversized.glb'))
