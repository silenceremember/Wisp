"""Windows x64. Python 3.11+, Git for Windows, stable Rust MSVC and Windows SDK."""
import argparse,os,shutil,subprocess,sys,tempfile,zipfile
from pathlib import Path
ROOT=Path(__file__).resolve().parent
REPOS={
 'WinRust':('https://github.com/HuhDept/WinRust.git','37fbcd8f91423e7a7f35fc35cd1173e8d02634f2'),
 'Smooth':('https://github.com/fursonek/smooth.git','54532c464760170e32c128003fa35e560bff170e')}
APPS='rs-shell rust-explorer rust-settings rtaskmgr-win32 wintools photoview wiztree rs-du rust-shortcuts rs-wallpaper'.split()
def run(*args,cwd=ROOT,out=False):
 return subprocess.run(args,cwd=cwd,check=True,stdout=subprocess.PIPE if out else None).stdout
def git(d,*args):
 return run('git','-c','http.sslBackend=openssl','-c','core.autocrlf=false',*args,cwd=d,out=True).decode().strip()
LAYER=ROOT
PROJECT="https://github.com/silenceremember/WinRustSmooth.git"
def integration(temp):
 global LAYER
 repo=Path(os.environ['LOCALAPPDATA'])/'WinRustSmooth/repos/WinRustSmooth.git'
 repo.mkdir(exist_ok=True,parents=True)
 if not (repo/'HEAD').is_file():git(repo,'init','--bare','.')
 if git(repo,'rev-parse','--is-bare-repository')!='true':raise RuntimeError(repo)
 git(repo,'fetch','--atomic','--no-tags',PROJECT,'+refs/heads/*:refs/remotes/upstream/*','+refs/tags/*:refs/tags/*')
 if git(repo,'rev-parse','--is-shallow-repository')!='false':raise RuntimeError('Incomplete Git history')
 rev=git(repo,'rev-parse','refs/remotes/upstream/main^{commit}')
 os.environ['WRS_REV']=rev
 print('WinRustSmooth',rev,flush=True)
 LAYER=temp/'integration'
 git(repo,'archive','--format=zip','--output='+str(temp/'layer.zip'),rev,'WinRust.patch','Smooth.patch','src/CuteBorders','src/Wisp','README-0.11.1.txt','brand.py')
 with zipfile.ZipFile(temp/'layer.zip') as z:z.extractall(LAYER)
def update(src,checkout=None,pinned=False):
 for name,(url,base) in REPOS.items():
  repo=Path(os.environ['LOCALAPPDATA'])/'WinRustSmooth/repos'/(name+'.git') if not checkout else Path(checkout).resolve()/name
  if not checkout:
   repo.mkdir(exist_ok=True,parents=True)
   if not (repo/'HEAD').is_file():git(repo,'init','--bare','.')
   if git(repo,'rev-parse','--is-bare-repository')!='true':raise RuntimeError(repo)
   git(repo,'fetch','--atomic','--no-tags',url,'+refs/heads/*:refs/remotes/upstream/*','+refs/tags/*:refs/tags/*')
   if git(repo,'rev-parse','--is-shallow-repository')!='false':raise RuntimeError('Incomplete Git history')
  sha=base if checkout or pinned else git(repo,'rev-parse','refs/remotes/upstream/main^{commit}')
  d=src/name
  d.mkdir(parents=True)
  z=src.parent/(name+'.zip')
  git(repo,'archive','--format=zip','--output='+str(z),sha)
  with zipfile.ZipFile(z) as a:a.extractall(d)
  os.environ['GIT_CEILING_DIRECTORIES']=str(src)
  git(d,'apply','-C1','--whitespace=nowarn',str(LAYER/(name+'.patch')))
  print(name,sha,flush=True)
  REPOS[name]=(url,sha)
 shutil.copytree(LAYER/'src/Wisp',src/'Wisp')
 shutil.copytree(LAYER/'src/CuteBorders',src/'CuteBorders',ignore=shutil.ignore_patterns('target','.git'))
 run(sys.executable,LAYER/'brand.py',src)
 status=src/'WinRust/src/upstream.rs'
 body=status.read_text('utf-8-sig')
 import re
 for n,(url,sha) in REPOS.items():
  body=re.sub(re.escape(url)+r'","[0-9a-f]{40}',url+'","'+sha,body)
 status.write_text(body,'utf8')
def stage(src,artifacts):
 w=src/'WinRust'
 d=w/'payload'
 d.mkdir(exist_ok=True)
 names=[]
 for name in APPS+['rs','rs-launcher','smooth','cute-borders']:
  f=name+'.exe'
  shutil.copyfile(artifacts(name)/f,d/f)
  names.append(f)
 for path in ['Smooth/LICENSE','WinRust/LICENSE-MIT','WinRust/LICENSE-APACHE','CuteBorders/LICENSE-CuteBorders','CuteBorders/default.yaml']:
  f=Path(path).name
  names.append(f)
  shutil.copyfile(src/path,d/f)
 for file in sorted((src/'Wisp').iterdir()):
  if file.suffix not in ('.cur','.ani'):continue
  f='wisp-'+file.name
  names.append(f)
  shutil.copyfile(file,d/f)
 names.append('Sources.zip')
 (w/'payload.txt').write_text('\n'.join(sorted(names))+'\n','utf8')
 with zipfile.ZipFile(d/'Sources.zip','w',compression=zipfile.ZIP_DEFLATED,compresslevel=6) as z:
  for f in sorted(src.rglob('*')):
   rel=f.relative_to(src)
   if not f.is_file() or set(rel.parts)&{'payload','target','.git','__pycache__'}:continue
   z.write(f,'src/'+rel.as_posix())
  for f in ['README-0.11.1.txt','Smooth.patch','WinRust.patch','brand.py']:z.write(LAYER/f,f)
  body=Path(__file__).read_text('utf-8-sig')
  import re
  for n,(url,sha) in REPOS.items():
   body=re.sub(re.escape(url)+r"','[0-9a-f]{40}",url+"','"+sha,body)
  z.writestr('rebuild.py',body)
  z.writestr('revision.txt',os.environ.get('WRS_REV',''))
def build(src):
 target=ROOT/'target'
 os.environ['CARGO_TARGET_DIR']=str(target)
 w=src/'WinRust'
 def cargo(d,*args,locked=True):
  run('cargo',args[0],'--manifest-path',d/'Cargo.toml','--release',*(['--locked'] if locked else []),*args[1:])
 cargo(w,'build',*[x for n in APPS for x in ['-p',n]])
 cargo(w/'plugins/rust-search','build','--bins')
 cargo(src/'Smooth','build','-p','smooth-shell',locked=False)
 cargo(src/'CuteBorders','build')
 cargo(src/'CuteBorders','test')
 cargo(src/'Smooth','test','-p','smooth-platform','--lib','--','fusion::','sharing::')
 cargo(w,'test','-p','rs-shell','--bin','rs-shell')
 stage(src,lambda _:target/'release')
 cargo(w,'test','-p','plugin-launcher','--test','install-selection','--test','installer-desktop')
 cargo(w,'build','-p','plugin-launcher')
 exe=target/'release/plugin-launcher.exe'
 run(exe,'--verify')
 out=ROOT/'outputs'/('WinRustSmooth-'+'-'.join(s[:8] for u,s in REPOS.values())+'.exe')
 out.parent.mkdir(exist_ok=True)
 shutil.copyfile(exe,out)
 print(out)
if __name__=='__main__':
 p=argparse.ArgumentParser()
 p.add_argument('--pinned',action='store_true')
 p.add_argument('--latest' ,action='store_true')
 p.add_argument('--check-patch',metavar='CLONES')
 args=p.parse_args()
 if (ROOT/'revision.txt').is_file():os.environ['WRS_REV']=(ROOT/'revision.txt').read_text().strip()
 elif (ROOT/'.git').is_dir():os.environ['WRS_REV']=git(ROOT,'rev-parse','HEAD')
 if args.latest or args.check_patch or args.pinned or not (ROOT/'src/WinRust').is_dir():
  import uuid
  work=ROOT/('.build-'+uuid.uuid4().hex)
  work.mkdir()
  try:
   src=work/'src'
   if args.latest:integration(work)
   update(src,args.check_patch,not args.latest)
   if not args.check_patch:build(src)
  finally:
   if work.resolve().parent==ROOT and not work.is_symlink():shutil.rmtree(work)
 else:build(ROOT/'src')

