"""Offline publication adapters: no network, tags, registry or credentials."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[2]
FAKE_GH = r'''#!/usr/bin/env python3
import hashlib,json,os,sys
from pathlib import Path
p=Path(os.environ['FIXTURE']); s=json.loads(p.read_text()); a=sys.argv[1:]
s.setdefault('calls',[]).append(a)
def save(): p.write_text(json.dumps(s))
def fail(): save(); sys.exit(1)
if s.get('api_error') and a[0]=='api': fail()
if a[0]=='api':
 endpoint=next(x for x in a if x.startswith('repos/'))
 if '/commits/' in endpoint: print(s['commit'])
 elif endpoint.endswith('/latest'): print(1)
 elif '?per_page' in endpoint: print(json.dumps([[s['release']] if s.get('release') else []]))
 elif '/releases/tags/' in endpoint: print(json.dumps(s['release']))
 else: fail()
elif a[:2]==['release','create']:
 assert '--prerelease' in a and '--latest=false' in a and '--verify-tag' in a
 s['release']={'tag_name':a[2],'prerelease':True,'draft':False,'assets':[]}
 if s.get('lost_create'): s['lost_create']=False; fail()
elif a[:2]==['release','upload']:
 assert '--clobber' not in a
 f=Path(a[3]); s['release']['assets'].append({'name':f.name,'state':'uploaded','digest':'sha256:'+hashlib.sha256(f.read_bytes()).hexdigest()})
 if s.get('lost_upload'): s['lost_upload']=False; fail()
else: fail()
save()
'''

class Candidate(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)
        self.bin = self.root / 'bin'; self.bin.mkdir()
        gh = self.bin / 'gh'; gh.write_text(FAKE_GH); gh.chmod(0o755)
        self.assets = self.root / 'artifacts'; self.assets.mkdir()
        for target in ['aarch64-apple-darwin', 'x86_64-unknown-linux-gnu']:
            name = f'azami-{target}.tar.xz'
            (self.assets/name).write_bytes(b'fixture archive')
            digest = hashlib.sha256(b'fixture archive').hexdigest()
            (self.assets/(name+'.sha256')).write_text(f'{digest}  {name}\n')
        self.tag = 'v0.0.3-rc.1'; self.commit = 'a'*40
        self.manifest = self.root/'manifest.json'
        self.manifest.write_text(json.dumps(dict(announcement_tag=self.tag, announcement_is_prerelease=True, publish_prereleases=False, announcement_title=self.tag, artifacts={})))
        self.state = self.root/'state.json'
        self.state.write_text(json.dumps({'commit':self.commit}))
        self.env = {**os.environ, 'PATH':str(self.bin)+os.pathsep+os.environ['PATH'], 'FIXTURE':str(self.state), 'RELEASE_TAG':self.tag, 'RELEASE_COMMIT':self.commit, 'GITHUB_REPOSITORY':'fixture/azami'}
    def run_publish(self):
        return subprocess.run(['bash', str(ROOT/'.config/release/publish-candidate.sh'), str(self.manifest), str(self.assets)], env=self.env, capture_output=True)
    def state_update(self, **values):
        s=json.loads(self.state.read_text()); s.update(values); self.state.write_text(json.dumps(s))
    def writes(self):
        return [a for a in json.loads(self.state.read_text()).get('calls',[]) if a[0]=='release']
    def test_create_then_verified_noop(self):
        self.assertEqual(self.run_publish().returncode,0)
        self.state_update(calls=[])
        self.assertEqual(self.run_publish().returncode,0)
        self.assertEqual(self.writes(),[])
    def test_lost_responses_resume_missing_only(self):
        for key in ['lost_create','lost_upload']:
            with self.subTest(key=key):
                self.state.write_text(json.dumps({'commit':self.commit,key:True}))
                self.assertNotEqual(self.run_publish().returncode,0)
                self.state_update(calls=[])
                self.assertEqual(self.run_publish().returncode,0)
                self.assertFalse(any(a[1]=='create' for a in self.writes()))
    def test_conflicting_bytes_and_unknown_state_stop(self):
        self.assertEqual(self.run_publish().returncode,0)
        release=json.loads(self.state.read_text())['release']
        release['assets'][0]['digest']='sha256:'+'b'*64
        self.state_update(release=release,calls=[])
        self.assertNotEqual(self.run_publish().returncode,0)
        self.assertEqual(self.writes(),[])
        self.state_update(api_error=True,calls=[])
        self.assertNotEqual(self.run_publish().returncode,0)
        self.assertEqual(self.writes(),[])
    def test_bad_classification_and_tag_revision_stop(self):
        self.env['RELEASE_TAG']='v0.0.3-dev'
        self.assertNotEqual(self.run_publish().returncode,0)
        self.assertEqual(self.writes(),[])
        self.env['RELEASE_TAG']=self.tag
        self.state_update(commit='b'*40)
        self.assertNotEqual(self.run_publish().returncode,0)
        self.assertEqual(self.writes(),[])
    def test_plan_and_evidence(self):
        for prerelease in [True,False]:
            manifest=json.loads(self.manifest.read_text());manifest['announcement_is_prerelease']=prerelease
            self.manifest.write_text(json.dumps(manifest))
            r=subprocess.run(['bash',str(ROOT/'.config/release/check-plan.sh'),str(self.manifest),self.tag],capture_output=True)
            self.assertEqual(r.returncode==0,prerelease)
        evidence=self.root/'evidence.json'
        for sha in [self.commit,'b'*40]:
            evidence.write_text(json.dumps(dict(head_sha=sha,conclusion='success',status='completed',event='workflow_dispatch',path='.github/workflows/platform-check.yml')))
            r=subprocess.run(['bash',str(ROOT/'.config/release/check-evidence.sh'),self.commit,str(evidence)],capture_output=True)
            self.assertEqual(r.returncode==0,sha==self.commit)
    def test_checkout_revision_mismatch_is_rejected(self):
        git = self.bin/'git'
        git.write_text('#!/bin/sh\nprintf "%s\\n" "$CHECKOUT_SHA"\n'); git.chmod(0o755)
        for head, expected, checkout in [(self.commit,self.commit,self.commit),('b'*40,self.commit,'b'*40),(self.commit,self.commit,'b'*40)]:
            env={**self.env,'GITHUB_SHA':head,'EXPECTED_COMMIT':expected,'CHECKOUT_SHA':checkout}
            result=subprocess.run(['bash',str(ROOT/'.config/release/check-revision.sh')],env=env,capture_output=True)
            self.assertEqual(result.returncode==0,head==expected==checkout)
    def test_metadata_and_checksum_fail_before_writes(self):
        self.assertEqual(self.run_publish().returncode,0)
        release=json.loads(self.state.read_text())['release']; release['prerelease']=False
        self.state_update(release=release,calls=[])
        self.assertNotEqual(self.run_publish().returncode,0)
        self.assertEqual(self.writes(),[])
        next(self.assets.glob('*.tar.xz')).write_bytes(b'corrupt')
        self.assertNotEqual(self.run_publish().returncode,0)
        self.assertEqual(self.writes(),[])
    def test_stable_plan_and_channel_configuration(self):
        manifest=json.loads(self.manifest.read_text()); manifest.update(announcement_tag='v0.0.3',announcement_is_prerelease=False)
        self.manifest.write_text(json.dumps(manifest))
        self.assertEqual(subprocess.run(['bash',str(ROOT/'.config/release/check-plan.sh'),str(self.manifest),'v0.0.3'],capture_output=True).returncode,0)
        config=(ROOT/'Cargo.toml').read_text()
        for setting in ['installers = []','publish-prereleases = false','force-latest = false']:
            self.assertIn(setting,config)
        workflow=(ROOT/'.github/workflows/release.yml').read_text()
        self.assertIn("!fromJson(needs.plan.outputs.val).announcement_is_prerelease",workflow)
        self.assertIn('publish-candidate.sh dist-manifest.json artifacts',workflow)
        self.assertIn('stable v-prefixed tag',(ROOT/'.github/workflows/homebrew-bump.yml').read_text())

    def test_image_entry_gates(self):
        check=(ROOT/'.github/workflows/server-image-check.yml').read_text()
        publish=(ROOT/'.github/workflows/server-image-publish.yml').read_text()
        self.assertIn("'!v*-*'",check)
        self.assertIn("!contains(inputs.tag || github.ref_name, '-')",check)
        self.assertIn("!contains(inputs.tag, '-')",publish)
        for tag in ['v0.0.3-rc.1','v0.0.3-dev','v0.0.3']:
            self.assertEqual('-' not in tag,tag=='v0.0.3')
        self.assertIn('docker push "$reference"',publish)

if __name__=='__main__': unittest.main()
