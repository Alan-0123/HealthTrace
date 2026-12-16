# HealthTrace 自己打包发布教程

适用版本：v1.0.8 之后。  
目标：把本机代码打包成 Windows 安装包，发布到 GitHub Release，并让应用内更新器能检测到新版本。

本文默认使用 **Git Bash + pnpm + Tauri 2 + GitHub API**。当前仓库：

```text
owner  = Alan-0123
repo   = HealthTrace
branch = main
```

当前示例版本：从 `1.0.8` 升到 `1.0.9`。

---

## 一、发版前先记住三件事

1. **先打回滚 tag，再改代码。**
2. **版本号必须四处同步：**
   - `package.json`
   - `src-tauri/Cargo.toml`
   - `src-tauri/Cargo.lock`
   - `src-tauri/tauri.conf.json`
3. **GitHub Release 必须上传三个文件：**
   - `HealthTrace_<版本>_x64-setup.exe`
   - `HealthTrace_<版本>_x64-setup.exe.sig`
   - `latest.json`

只要少一个，应用内更新就可能失败。

---

## 二、准备环境变量

在 Git Bash 里先设置项目路径：

```bash
PROJECT="E:/ProjectsPath/AiProject/WorkBuudyProject/HealthTrace"
NEW_VERSION="1.0.9"
TAG="v${NEW_VERSION}"
```

签名私钥路径：

```text
C:/Users/Micro/.tauri/healthtrace.key
```

如果私钥路径不同，下面构建命令里的 `TAURI_SIGNING_PRIVATE_KEY` 要改成实际路径。

---

## 三、标准发版流程

### 第 0 步：确认工作区状态

```bash
git -C "$PROJECT" status --short --branch
git -C "$PROJECT" log -5 --oneline
```

如果看到未提交改动，先确认这些改动是不是要一起发版。

---

### 第 1 步：打回滚 tag

**在改代码之前打。**

例如本次要改列表列宽：

```bash
git -C "$PROJECT" tag v1.0.8-pre-xxx-20261215
git -C "$PROJECT" rev-parse --short v1.0.8-pre-xxx-20261215
```

tag 名字建议格式：

```text
v<当前版本>-pre-<改动简述>-<日期>
```

例如：

```text
v1.0.8-pre-dict-column-width-fix-20261215
```

---

### 第 2 步：跑测试

前端类型检查：

```bash
pnpm --dir "$PROJECT" typecheck
```

Rust 后端测试：

```bash
NO_PROXY="*" no_proxy="*" cargo test --manifest-path "$PROJECT/src-tauri/Cargo.toml" --lib
```

如果改了 PDF sidecar，还要跑：

```bash
python "$PROJECT/tools/pdf_sidecar/verify.py"
```

如果改了 `extract_pdf.py`，必须先重建 exe：

```bash
python "$PROJECT/tools/pdf_sidecar/build_sidecar.py"
```

---

### 第 3 步：提交功能改动

假设已经改好了代码：

```bash
git -C "$PROJECT" status --short
git -C "$PROJECT" add <改动文件>
git -C "$PROJECT" commit -m "feat(xxx): 说明这次改了什么"
```

示例：

```bash
git -C "$PROJECT" add src/views/dictionary/DictionaryView.vue
git -C "$PROJECT" commit -m "style(dictionary): 调整列表列宽"
```

---

### 第 4 步：升级版本号

修改四个文件：

```text
package.json
src-tauri/Cargo.toml
src-tauri/Cargo.lock
src-tauri/tauri.conf.json
```

把旧版本替换为新版本。

例如从 `1.0.8` 改成 `1.0.9`：

```json
"version": "1.0.9"
```

`Cargo.toml` 是：

```toml
version = "1.0.9"
```

`Cargo.lock` 只改 health-trace 自己的那一段：

```toml
[[package]]
name = "health-trace"
version = "1.0.9"
```

然后更新发布说明文档：

```text
docs/UPDATE_GUIDE.md
```

需要同步改的地方：

- 当前版本
- “从旧版本升级到 x.y.z”标题
- 安装包文件名
- 更新示例
- 底部版本表
- 新版本补充说明

可以用这个命令检查还有没有旧版本号：

```bash
grep -n "1\.0\.8" "$PROJECT/docs/UPDATE_GUIDE.md"
```

历史说明里的旧版本号不用全部改，只改当前版本相关位置。

提交版本号：

```bash
git -C "$PROJECT" diff --check
git -C "$PROJECT" add docs/UPDATE_GUIDE.md package.json src-tauri/Cargo.toml src-tauri/Cargo.lock src-tauri/tauri.conf.json
git -C "$PROJECT" commit -m "chore(release): 升级版本到 v${NEW_VERSION}"
```

---

### 第 5 步：处理 dist/assets 老问题

这个项目遇到过：`dist/assets` 里文件超过 50 个时，Vite 增量构建可能残留旧文件。

构建前先备份旧产物：

```bash
BACKUP="$PROJECT/.workbuddy/old-dist-assets/assets-$(date +%Y%m%d-%H%M)"
if [ -e "$BACKUP" ]; then
  echo "TARGET_EXISTS"
else
  mv "$PROJECT/dist/assets" "$BACKUP"
  mkdir -p "$PROJECT/dist/assets"
  echo "MOVED_TO=$BACKUP"
fi
```

---

### 第 6 步：带签名构建

```bash
NO_PROXY="*" no_proxy="*" \
TAURI_SIGNING_PRIVATE_KEY="C:/Users/Micro/.tauri/healthtrace.key" \
pnpm --dir "$PROJECT" tauri build
```

成功后应看到：

```text
Finished 1 bundle at:
.../src-tauri/target/release/bundle/nsis/HealthTrace_<版本>_x64-setup.exe

Finished 1 updater signature at:
.../HealthTrace_<版本>_x64-setup.exe.sig
```

构建输出目录：

```bash
BUNDLE="$PROJECT/src-tauri/target/release/bundle/nsis"
```

---

### 第 7 步：生成 latest.json

```bash
RELEASE_NOTES="这里写本次更新说明，一句话说清楚。" \
pnpm --dir "$PROJECT" release:latest
```

生成文件：

```text
src-tauri/target/release/bundle/nsis/latest.json
```

检查内容：

```bash
cat "$BUNDLE/latest.json"
```

重点看：

- `version` 是否是新版本
- `notes` 是否正确
- `url` 是否指向 `releases/download/v<版本>/HealthTrace_<版本>_x64-setup.exe`
- `signature` 是否非空

---

### 第 8 步：推送代码

优先正常推送：

```bash
NO_PROXY="*" no_proxy="*" git -C "$PROJECT" push origin main
```

如果推送成功，继续第 9 步。

如果提示：

```text
! [rejected] main -> main (fetch first)
```

看本文后面的「远端分叉备用方案」。

不要直接 `git push --force`。

---

### 第 9 步：创建 GitHub Release

先取 GitHub token：

```bash
TOKEN=$(printf 'protocol=https\nhost=github.com\n\n' | git -C "$PROJECT" credential fill 2>/dev/null | awk -F= '/^password=/{print substr($0,10)}')
```

如果 `TOKEN` 为空，需要先配置 Git 凭据管理器，或提供 GitHub Personal Access Token。不要把 token 写进任何文件。

创建 Release：

```bash
RELEASE_NOTES="这里写本次更新说明。"

BODY=$(TAG="$TAG" NEW_VERSION="$NEW_VERSION" RELEASE_NOTES="$RELEASE_NOTES" node -e '
const notes = process.env.RELEASE_NOTES;
console.log(JSON.stringify({
  tag_name: process.env.TAG,
  target_commitish: "main",
  name: `HealthTrace ${process.env.NEW_VERSION}`,
  body: notes,
  draft: false,
  prerelease: false
}));
')

curl --noproxy '*' -sS --fail-with-body \
  -X POST "https://api.github.com/repos/Alan-0123/HealthTrace/releases" \
  -H "Authorization: Bearer $TOKEN" \
  -H "Accept: application/vnd.github+json" \
  -H "X-GitHub-Api-Version: 2022-11-28" \
  --data-binary "$BODY" \
| node -e "let s='';process.stdin.on('data',d=>s+=d).on('end',()=>{const j=JSON.parse(s);console.log(JSON.stringify({id:j.id,tag_name:j.tag_name,html_url:j.html_url},null,2))})"
```

上面命令会输出 `id`，例如：

```json
{
  "id": 483016260,
  "tag_name": "v1.0.9",
  "html_url": "https://github.com/Alan-0123/HealthTrace/releases/tag/v1.0.9"
}
```

把 `id` 记下来：

```bash
RELEASE_ID="上一步输出的id"
```

---

### 第 10 步：上传三个资产

```bash
set -e

BUNDLE="$PROJECT/src-tauri/target/release/bundle/nsis"

for name in \
  "HealthTrace_${NEW_VERSION}_x64-setup.exe" \
  "HealthTrace_${NEW_VERSION}_x64-setup.exe.sig" \
  "latest.json"
do
  curl --noproxy '*' -sS --fail-with-body \
    -X POST "https://uploads.github.com/repos/Alan-0123/HealthTrace/releases/${RELEASE_ID}/assets?name=${name}" \
    -H "Authorization: Bearer $TOKEN" \
    -H "Accept: application/vnd.github+json" \
    -H "Content-Type: application/octet-stream" \
    --data-binary "@${BUNDLE}/${name}" \
    -o /dev/null \
    -w "%{http_code} ${name}\n"
done
```

三个文件都应该返回 `201`。

---

### 第 11 步：核对发布结果

```bash
curl --noproxy '*' -sS \
  "https://api.github.com/repos/Alan-0123/HealthTrace/releases/tags/${TAG}" \
  -H "Authorization: Bearer $TOKEN" \
  -H "Accept: application/vnd.github+json" \
| node -e "let s='';process.stdin.on('data',d=>s+=d).on('end',()=>{const j=JSON.parse(s);console.log(j.tag_name,j.html_url);j.assets.forEach(a=>console.log(a.name,a.state,a.size))})"
```

应看到三个资产都是 `uploaded`。

Release 页面：

```text
https://github.com/Alan-0123/HealthTrace/releases/tag/v1.0.9
```

---

## 四、远端分叉备用方案

### 为什么会发生

之前本机 `git push` 多次失败，后来用 GitHub API 直接重建提交。

结果是：本地和远端的**文件内容一样**，但**提交 SHA 不一样**。

所以本地会显示：

```text
main...origin/main [ahead N]
```

这时再执行 `git push` 会被拒绝：

```text
! [rejected] main -> main (fetch first)
```

不要 force push。

### 处理方式

用 GitHub Git Data API 把本地改动重新做成两个提交，放到远端 `main` 上：

1. 读取远端 main 当前 SHA 和 tree SHA。
2. 上传本地改动文件为 blob。
3. 创建 tree。
4. 创建 commit。
5. 更新 `refs/heads/main`。

下面是可复用脚本模板，保存为：

```text
.workbuddy/publish-next.mjs
```

> 注意：这是临时脚本，发布完可以删掉。

```js
import { execFileSync } from 'node:child_process';
import fs from 'node:fs';

const token = process.env.GH_TOKEN;
if (!token) throw new Error('GH_TOKEN missing');

const base = '/repos/Alan-0123/HealthTrace';

function api(method, path, body) {
  const args = [
    '--noproxy', '*', '-sS', '--fail-with-body', '-X', method,
    `https://api.github.com${path}`,
    '-H', `Authorization: Bearer ${token}`,
    '-H', 'Accept: application/vnd.github+json',
    '-H', 'X-GitHub-Api-Version: 2022-11-28',
  ];
  if (body !== undefined) {
    args.push('-H', 'Content-Type: application/json', '--data-binary', '@-');
  }
  const out = execFileSync('curl', args, {
    input: body === undefined ? undefined : JSON.stringify(body),
    encoding: 'utf8',
  });
  return out ? JSON.parse(out) : {};
}

function committer(date) {
  return { name: 'Alan-0123', email: 'Alan-0123@users.noreply.github.com', date };
}

function entriesFor(root, paths) {
  return paths.map((path) => ({
    path,
    mode: '100644',
    type: 'blob',
    sha: api('POST', `${base}/git/blobs`, {
      content: fs.readFileSync(`${root}/${path}`, 'utf8'),
      encoding: 'utf-8',
    }).sha,
  }));
}

const ref = api('GET', `${base}/git/ref/heads/main`);
if (ref.object.sha !== process.env.EXPECTED_PARENT) {
  throw new Error(`remote main mismatch: ${ref.object.sha}`);
}

const root = process.env.PROJECT_ROOT;

// 这里按本次提交拆分文件路径
const featurePaths = JSON.parse(process.env.FEATURE_PATHS);
const versionPaths = [
  'docs/UPDATE_GUIDE.md',
  'package.json',
  'src-tauri/Cargo.lock',
  'src-tauri/Cargo.toml',
  'src-tauri/tauri.conf.json',
];

const tree1 = api('POST', `${base}/git/trees`, {
  base_tree: process.env.BASE_TREE,
  tree: entriesFor(root, featurePaths),
}).sha;

const commit1 = api('POST', `${base}/git/commits`, {
  message: process.env.MSG_1,
  tree: tree1,
  parents: [process.env.EXPECTED_PARENT],
  author: committer(process.env.DATE_1),
  committer: committer(process.env.DATE_1),
}).sha;

const tree2 = api('POST', `${base}/git/trees`, {
  base_tree: tree1,
  tree: entriesFor(root, versionPaths),
}).sha;

const commit2 = api('POST', `${base}/git/commits`, {
  message: process.env.MSG_2,
  tree: tree2,
  parents: [commit1],
  author: committer(process.env.DATE_2),
  committer: committer(process.env.DATE_2),
}).sha;

api('PATCH', `${base}/git/refs/heads/main`, { sha: commit2, force: false });

console.log(JSON.stringify({
  commit1,
  commit2,
  remoteMain: api('GET', `${base}/git/ref/heads/main`).object.sha,
}, null, 2));
```

读取远端当前 SHA：

```bash
TOKEN=$(printf 'protocol=https\nhost=github.com\n\n' | git -C "$PROJECT" credential fill 2>/dev/null | awk -F= '/^password=/{print substr($0,10)}')

REMOTE_SHA=$(curl --noproxy '*' -sS \
  "https://api.github.com/repos/Alan-0123/HealthTrace/git/ref/heads/main" \
  -H "Authorization: Bearer $TOKEN" \
  -H "Accept: application/vnd.github+json" \
| node -e "let s='';process.stdin.on('data',d=>s+=d).on('end',()=>console.log(JSON.parse(s).object.sha))")

REMOTE_TREE=$(curl --noproxy '*' -sS \
  "https://api.github.com/repos/Alan-0123/HealthTrace/git/commits/${REMOTE_SHA}" \
  -H "Authorization: Bearer $TOKEN" \
  -H "Accept: application/vnd.github+json" \
| node -e "let s='';process.stdin.on('data',d=>s+=d).on('end',()=>console.log(JSON.parse(s).tree.sha))")
```

读取本地两个提交时间和消息：

```bash
git -C "$PROJECT" cat-file commit <功能提交短SHA> | sed -n '1,8p'
git -C "$PROJECT" cat-file commit <版本提交短SHA> | sed -n '1,8p'
```

会看到类似：

```text
author Alan-0123 <Alan-0123@users.noreply.github.com> 1797329176 +0800
```

把时间戳转成 API 要的日期：

```bash
D1=$(TZ=Asia/Shanghai date -d @<时间戳1> +%Y-%m-%dT%H:%M:%S%:z)
D2=$(TZ=Asia/Shanghai date -d @<时间戳2> +%Y-%m-%dT%H:%M:%S%:z)
```

执行同步：

```bash
GH_TOKEN="$TOKEN" \
EXPECTED_PARENT="$REMOTE_SHA" \
BASE_TREE="$REMOTE_TREE" \
DATE_1="$D1" \
DATE_2="$D2" \
MSG_1="功能提交说明" \
MSG_2="chore(release): 升级版本到 v${NEW_VERSION}" \
FEATURE_PATHS='["src/views/dictionary/DictionaryView.vue"]' \
PROJECT_ROOT="$PROJECT" \
node "$PROJECT/.workbuddy/publish-next.mjs"
```

同步完成后，再核对远端版本文件：

```bash
curl --noproxy '*' -sS \
  "https://raw.githubusercontent.com/Alan-0123/HealthTrace/main/package.json" \
| grep '"version"'
```

应显示新版本号。

最后删除临时脚本：

```bash
rm -f "$PROJECT/.workbuddy/publish-next.mjs"
```

---

## 五、常见坑

### 1. `git push` 被拒绝

原因通常是远端有 API 重建提交，SHA 不同。不要 force push。用上面的 API 备用方案。

### 2. cargo 命令连不上

加：

```bash
NO_PROXY="*" no_proxy="*"
```

本项目系统代理经常失效。

### 3. `dist/assets` 构建后混进旧文件

构建前按第 5 步备份并清空 `dist/assets`。

### 4. 签名构建没签名

确认命令带了：

```bash
TAURI_SIGNING_PRIVATE_KEY="C:/Users/Micro/.tauri/healthtrace.key"
```

并确认构建日志出现：

```text
Finished 1 updater signature
```

### 5. 应用内更新检测不到

按这个顺序查：

1. `tauri.conf.json` 版本是否新版本。
2. `latest.json` 里 `version` 是否新版本。
3. `latest.json` 的 URL 是否指向对应版本安装包的 Release 地址。
4. `.sig` 文件是否上传。
5. Release 是否 `published`，不是 draft。

### 6. 本地显示 ahead N

如果已经通过 API 同步内容，且远端 `package.json`、关键源码文件都核对过，本地 ahead 只是 SHA 不一致造成的，不影响发布。不要随便 reset。

---

## 六、最简命令清单

熟练后可以按这个顺序执行：

```bash
# 1. 状态
git -C "$PROJECT" status --short --branch

# 2. 回滚点
git -C "$PROJECT" tag v<旧版本>-pre-xxx-<日期>

# 3. 测试
pnpm --dir "$PROJECT" typecheck
NO_PROXY="*" no_proxy="*" cargo test --manifest-path "$PROJECT/src-tauri/Cargo.toml" --lib

# 4. 提交功能改动
git -C "$PROJECT" add <文件>
git -C "$PROJECT" commit -m "<说明>"

# 5. 改四处版本号 + UPDATE_GUIDE.md
git -C "$PROJECT" diff --check
git -C "$PROJECT" add package.json src-tauri/Cargo.toml src-tauri/Cargo.lock src-tauri/tauri.conf.json docs/UPDATE_GUIDE.md
git -C "$PROJECT" commit -m "chore(release): 升级版本到 v${NEW_VERSION}"

# 6. 备份 dist/assets
BACKUP="$PROJECT/.workbuddy/old-dist-assets/assets-$(date +%Y%m%d-%H%M)"
mv "$PROJECT/dist/assets" "$BACKUP"
mkdir -p "$PROJECT/dist/assets"

# 7. 构建
NO_PROXY="*" no_proxy="*" TAURI_SIGNING_PRIVATE_KEY="C:/Users/Micro/.tauri/healthtrace.key" pnpm --dir "$PROJECT" tauri build

# 8. 生成 latest.json
RELEASE_NOTES="<更新说明>" pnpm --dir "$PROJECT" release:latest

# 9. 推送（失败就走 API 备用方案）
NO_PROXY="*" no_proxy="*" git -C "$PROJECT" push origin main

# 10. 创建 Release + 上传三件套
# 见第九、第十步
```

---

## 七、发版完成后应记录的信息

建议每次发版后在本项目当天工作日志里记录：

- 回滚 tag
- 本地提交 SHA
- 远端同步提交 SHA（如果用了 API）
- Release 链接
- 测试结果
- 是否上传三个资产
- 本地是否 ahead N

这样下次出问题时能快速回退或定位。
