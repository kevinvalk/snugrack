// Files in and out. In: device models for the viewer and the triangles the
// core analyzes, in meters as glTF defines; STL has no unit of its own, and CAD tools write
// millimeters. Out: printable parts as binary STL. Both ways: racks as files of their own.

import { strFromU8, strToU8, unzipSync, zip, zipSync } from 'fflate';
import * as THREE from 'three';
import { GLTFLoader } from 'three/examples/jsm/loaders/GLTFLoader.js';
import { DRACO_GLTF_CONFIG, DRACOLoader } from 'three/examples/jsm/loaders/DRACOLoader.js';
import { STLLoader } from 'three/examples/jsm/loaders/STLLoader.js';
import { STLExporter } from 'three/examples/jsm/exporters/STLExporter.js';
import type { ExportPart, PartMesh } from './engine/engine.ts';
import type { Doc, Size } from './studio.svelte.ts';

export const MODEL_FILES = '.glb,.stl';

/** STLs and boxes come without a look of their own: they get the white, matte plastic of UniFi's models. */
const PLASTIC = new THREE.MeshStandardMaterial({ color: 0xf2f2f2, roughness: 0.7, metalness: 0 });

const gltf = new GLTFLoader().setDRACOLoader(new DRACOLoader().setDecoderPath(DRACO_GLTF_CONFIG));

export interface LoadedModel {
  scene: THREE.Object3D;
  /** World-space triangles in meters, flat xyz per vertex. */
  positions?: Float32Array;
}

export async function loadModel(name: string, data: ArrayBuffer): Promise<LoadedModel> {
  let scene: THREE.Object3D;
  if (name.toLowerCase().endsWith('.stl')) {
    const mesh = new THREE.Mesh(new STLLoader().parse(data), PLASTIC);
    mesh.scale.setScalar(0.001);
    scene = new THREE.Group().add(mesh);
  } else {
    scene = (await gltf.parseAsync(data, '')).scene;
  }
  scene.updateMatrixWorld(true);
  const meshes: THREE.Mesh[] = [];
  let count = 0;
  scene.traverse((object) => {
    if (!(object instanceof THREE.Mesh)) return;
    meshes.push(object);
    count += (object.geometry.index ?? object.geometry.attributes.position).count;
  });
  if (!count) throw new Error('This file has no triangles.');
  const positions = new Float32Array(count * 3);
  const v = new THREE.Vector3();
  let at = 0;
  for (const { geometry, matrixWorld } of meshes) {
    const { index, attributes: { position } } = geometry;
    for (let i = 0; i < (index ?? position).count; i++) {
      v.fromBufferAttribute(position, index ? index.getX(i) : i).applyMatrix4(matrixWorld).toArray(positions, at);
      at += 3;
    }
  }
  return { scene, positions };
}

/** A box device as the viewer shows it, in the device frame: centered, on y = 0, front at z = 0. */
export function boxScene([w, h, d]: Size): THREE.Object3D {
  const mesh = new THREE.Mesh(new THREE.BoxGeometry(w, h, d), PLASTIC);
  mesh.position.set(0, h / 2, -d / 2);
  return new THREE.Group().add(mesh);
}

/** A part as a binary STL, with `said` in its header: the 80 bytes the format leaves for a comment. */
export function stl({ positions, indices, bed, size }: PartMesh, said: string): Uint8Array {
  const geometry = new THREE.BufferGeometry().setAttribute('position', new THREE.BufferAttribute(positions, 3));
  const mesh = new THREE.Mesh(geometry.setIndex(new THREE.BufferAttribute(indices, 1)));
  // Stand the L on the bed. Use the same precision as its vertices so its bottom lands at exactly zero.
  if (bed === 'side') mesh.matrixWorld.set(1, 0, 0, 0, 0, 0, -1, 0, 0, 1, 0, Math.fround(size[2] / 2), 0, 0, 0, 1);
  const view = new STLExporter().parse(mesh, { binary: true });
  const bytes = new Uint8Array(view.buffer);
  new TextEncoder().encodeInto(said, bytes.subarray(0, 80));
  return bytes;
}

/** A part keeps its basename in both formats, even where different names make the same slug. */
export function packParts(parts: { mesh: ExportPart; name: string; header: string }[], settings: string) {
  const files: Record<string, Uint8Array> = { 'settings.txt': strToU8(settings) };
  for (const { mesh, name: title, header } of parts) {
    const base = slug(title);
    let name = base;
    for (let n = 2; files[`${name}.stl`] || files[`${name}.step`]; n++) name = `${base}-${n}`;
    if (mesh.bed !== 'mill') files[`${name}.stl`] = stl(mesh, header);
    if (mesh.step) files[`${name}.step`] = strToU8(mesh.step);
  }
  return new Promise<Uint8Array>((resolve, reject) => {
    zip(files, (error, bytes) => error ? reject(error) : resolve(bytes));
  });
}

export function download(name: string, bytes: Uint8Array) {
  const a = document.createElement('a');
  a.href = URL.createObjectURL(new Blob([bytes as BlobPart]));
  a.download = name;
  a.click();
  setTimeout(() => URL.revokeObjectURL(a.href), 1000);
}

/** A file from a link, saying how much has come as it comes: `total` is 0 where the server doesn't say. */
export async function fetchFile(url: string, progress?: (got: number, total: number) => void, signal?: AbortSignal): Promise<Blob> {
  const response = await fetch(url, { signal });
  if (!response.ok) throw new Error(`${response.status} ${response.statusText}`);
  const total = Number(response.headers.get('content-length'));
  const chunks: Uint8Array[] = [];
  let got = 0;
  for await (const chunk of response.body!) {
    chunks.push(chunk);
    got += chunk.length;
    progress?.(got, total);
  }
  return new Blob(chunks as BlobPart[]);
}

/** A rack as a file: a zip of its document, as `rack.json`, and of the model files it holds, as `models/<id>`. */
export interface Rack {
  doc: Doc;
  files: Record<string, Uint8Array>;
}

export function packRack({ doc, files }: Rack): Uint8Array {
  const models = Object.entries(files).map(([id, bytes]) => [`models/${id}`, bytes]);
  return zipSync({ 'rack.json': strToU8(JSON.stringify(doc)), ...Object.fromEntries(models) });
}

/** Only what a rack is made of, of a file that may be anyone's: a file of a model the rack hasn't would only take room. */
export async function unpackRack(file: Blob): Promise<Rack> {
  const bytes = new Uint8Array(await file.arrayBuffer());
  const { 'rack.json': json, ...files } = unzipSync(bytes, { filter: ({ name }) => name === 'rack.json' || name.startsWith('models/') });
  if (!json) throw new Error('This isn’t a rack: it has no rack.json.');
  const doc: Doc = JSON.parse(strFromU8(json));
  const models = Object.entries(files).map(([path, bytes]) => [path.slice('models/'.length), bytes] as const);
  return { doc, files: Object.fromEntries(models.filter(([id]) => Object.hasOwn(doc.models, id))) };
}

export const slug = (s: string) => s.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^-|-$/g, '');
