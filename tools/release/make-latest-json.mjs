#!/usr/bin/env node
/** 根据已签名构建产物生成 Tauri Updater 使用的 latest.json。 */

import fs from 'node:fs';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const root = path.resolve(scriptDir, '../..');
const config = JSON.parse(
  fs.readFileSync(path.join(root, 'src-tauri/tauri.conf.json'), 'utf8'),
);
const version = String(config.version ?? '').trim();
if (!version) throw new Error('tauri.conf.json 缺少版本号');

const nsisDir = path.join(root, 'src-tauri/target/release/bundle/nsis');
const installer = `HealthTrace_${version}_x64-setup.exe`;
const signaturePath = path.join(nsisDir, `${installer}.sig`);
if (!fs.existsSync(signaturePath)) {
  throw new Error(`未找到签名文件：${signaturePath}\n请先用 TAURI_SIGNING_PRIVATE_KEY 构建。`);
}

const repo = process.env.RELEASE_REPO || 'Alan-0123/HealthTrace';
const tag = process.env.RELEASE_TAG || `v${version}`;
const notes =
  process.env.RELEASE_NOTES ||
  '应用内自动更新：新增检查字典列表排序，接入自动更新能力。';
const url = `https://github.com/${repo}/releases/download/${encodeURIComponent(tag)}/${installer}`;

const payload = {
  version,
  notes,
  pub_date: new Date().toISOString(),
  platforms: {
    'windows-x86_64': {
      signature: fs.readFileSync(signaturePath, 'utf8').trim(),
      url,
    },
  },
};

const output = path.join(nsisDir, 'latest.json');
fs.writeFileSync(output, `${JSON.stringify(payload, null, 2)}\n`, 'utf8');
console.log(`已生成：${output}`);
console.log(`更新地址：https://github.com/${repo}/releases/latest/download/latest.json`);
