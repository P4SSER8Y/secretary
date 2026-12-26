# secretary

![GitHub Actions](https://github.com/P4SSER8Y/secretary/actions/workflows/develop.yml/badge.svg)
![GitHub Actions](https://github.com/P4SSER8Y/secretary/actions/workflows/release.yml/badge.svg)

a server runned at home

## kindle

Generate kindle screen saver as dashboard. Inspired and powered by [pascalw/kindle-dash](https://github.com/pascalw/kindle-dash)

设备每次唤醒会先拉配置再刷新：

- `GET /kindle/cfg` 返回 JSON，`?format=text` 返回 `key=value`（Kindle 端用）
- `POST /kindle/cfg` 表单更新，支持 `sleep`（1/0 自动休眠）、`interval`（下次唤醒秒数）、`style`（样式，空=默认）
- 设备拉配置时带上自己已生效的 `applied_sleep/applied_interval/applied_style`，响应里会区分**待生效**（`sleep/interval/style`）和**设备已生效**（`applied` / `applied_*`），并给出 `pending` 标记
- `POST /kindle/image` 上传图片（multipart，字段名 `file`）：自动按 600×800 居中裁剪、转 16 级灰度、存到 `kindle.dashboard_path`，并直接返回处理后的 PNG

```sh
curl -X POST -d "interval=3600" http://<host>/kindle/cfg

curl -F "file=@photo.jpg" http://<host>/kindle/image -o out.png
curl -X POST -d "style=3" http://<host>/kindle/cfg   # 让 Kindle 显示这张图
```

## bark

Send some message to iPhone via [bark](https://github.com/finb/bark).

## qweather

Fetch weather forecast, powered by [QWeather](https://dev.qweather.com/).

## let_server_run
Communicate via Wechat, powered by [LetServerRun](https://letserver.run/).

## inbox
A pastebin supported files and text.

## hooks

一个通用 HTTP 收件箱：接受 `/hooks/<id>` 的 GET / POST / PUT / PATCH / DELETE 请求，鉴权通过后立即返回 `202`，再在后台执行配置的动作（`exec` / `http` / `file`），并把请求和动作结果追加到 JSONL 记录文件。动作按顺序执行，请求体、查询参数、请求头等可通过模板传给动作。

端点：

```sh
curl -X POST 'http://<host>:8000/hooks/note?name=today' \
  -H "Authorization: Bearer $TOKEN" \
  -H 'Content-Type: image/jpeg' \
  --data-binary @photo.jpg
```

- 鉴权：`Authorization: Bearer <token>` 或 `X-Hook-Token: <token>`
- token 按名字登记，`allow = ["*"]` 放行全部路由，也可以写 `allow = ["note", "forward"]` 限定路由
- 没有配置 token 时所有请求都会被拒绝
- 返回 `202` 里的 `request_id` 可用于对照日志；执行结果不会同步返回

配置（`Local.toml`，同时开启 `switches.hooks = true`）：

```toml
[default.hooks]
log = "hooks/requests.jsonl"   # 相对 data_path
preview_bytes = 4096
max_concurrency = 4
max_body_bytes = 67108864
timeout = 60                   # exec / http 的默认超时；0 表示不限时

[default.hooks.tokens]
phone = { token = "用 openssl rand -hex 32 生成", allow = ["*"] }

[default.hooks.routes.note]
[[default.hooks.routes.note.actions]]
type = "file"
path = "hooks/files/{{query.name}}"        # 相对 data_path，禁止绝对路径和 ..

[[default.hooks.routes.note.actions]]
type = "exec"
command = "/bin/sh"
args = ["-c", "echo \"$MSG\" >> hooks/notes.txt"]
env = { MSG = "{{body.message}}" }

[default.hooks.routes.motrix]
[[default.hooks.routes.motrix.actions]]
type = "http"
method = "POST"
url = "http://motrix:16800/jsonrpc"
[default.hooks.routes.motrix.actions.json]
jsonrpc = "2.0"
id = "inbox"
method = "aria2.addUri"
params = [["{{body.magnet}}"]]
```

`[default.hooks]` 对所有 profile 生效；只想让 release 生效时写 `[release.hooks]`。

模板变量：`{{ body.url }}`、`{{ query.name }}`、`{{ headers.x-name }}`、`{{ request.id }}`、`{{ hook.id }}`，数组可写成 `{{ body.items.0 }}`；支持 `{{ ... | urlencode }}`。`Content-Type: application/json` 会解析成对象，`application/x-www-form-urlencoded` 会解析成对象，其他请求体在合法 UTF-8 时作为字符串，否则 `body` 为 null（原始字节仍可被 `exec` / `file` / `http` 使用）。

动作：

- `exec`：启动命令，原始请求体从 stdin 传入；`args` / `env` 支持模板。另提供 `HOOK_ID`、`HOOK_REQUEST_ID`、`HOOK_METHOD`、`HOOK_CONTENT_TYPE`、`HOOK_REMOTE_IP`、`HOOK_BODY_BYTES` 环境变量；`cwd` 相对 `data_path`。退出码非 0 算失败。
- `http`：向目标发请求；不写 `json` / `body` 时默认转发原始请求体和 `Content-Type`。`headers` / `query` 支持模板，`json` 的值支持按 JSON 类型替换。目标非 2xx 算失败。
- `file`：把请求体或 `content` 模板写进文件；路径相对 `data_path`，`append` 可选。

路由默认在某个动作失败后停止，设置 `continue_on_error = true` 可继续执行剩余动作。`GET` 没有请求体。

记录文件是 JSONL（一行一个 JSON），事件包括 `received`、`action`、`completed` / `failed`；`preview_bytes` 控制请求体和命令/HTTP 输出在日志里的截断长度。目前不做日志轮转。

限制：multipart/form-data 不会拆分成字段；手机上传大文件时建议直接发原始 body，把文件名等放在 query 里，或者用 `exec` 脚本处理。动作是异步执行的，需要看结果时查记录文件。

## stream

只读观影记录。数据来自本地 git checkout（默认 `<data_path>/stream/blackbox`），`stream/*.yml` 是记录，`media/*` 是海报。

- `GET /stream/api/records` — 记录 JSON
- `GET /stream/api/records/<name>` — 原始 YAML
- `GET /stream/api/media/<name>` — 海报
- `POST /stream/api/sync` — 从配置的 remote 拉取更新并重载缓存
- `GET /stream/api/status` — 最近一次同步结果

`stream` 的 remote、分支和 SSH key 放在 `Local.toml`（不进仓库），例如：

```toml
[release.stream]
remote = "git@<host>:<owner>/<repo>.git"
branch = "root"
ssh_key = '''
-----BEGIN OPENSSH PRIVATE KEY-----
...
-----END OPENSSH PRIVATE KEY-----
'''
```

`repo_path` 默认 `stream/blackbox`，`known_hosts` 默认 `stream/known_hosts`，两者都相对 `data_path`。`POST /stream/api/sync` 使用 git fetch + reset，兼容上游 force push；没有定时拉取。

## tsdb
A wrapper for InfluxDB2.

## meme
Meme Heap
