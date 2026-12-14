# Plumb

开工与交付前阅读 [PerishLab 交付治理](https://github.com/PerishLab/.github/blob/main/GOVERNANCE.md)。组织级 Issue、pull request 与验收政策以它为准。

## Question

源与工具权威变化时，多代理会话如何让仓库结构、锁、Guard 证明与发布标记保持为真？过去每个产品各自实现同一套检查与交付约定，每次会话还要重建它们的关系。Plumb 携带一份可执行骨架并带到每个仓库。与既定形态的偏离是骨架缺陷。实践一旦定型，只保留一个默认；产品只声明身份与取值。

## Responsibility

Plumb 拥有 `plumb.toml` 仓库声明、Doctor 观测与 Guard 的暂存树证明。规则、Cookbook 与资产经 Depot 携带；不可变发布标记由 Plumb 盖印，出版交给 Wharf。它还提供共享实例身份，以及 Windtun 与 Brand 的静态检查。

仓库是骨架的活体标本。原型必须建成并发布才算标本。未行使的契约要显式写明。先交付检查，再交付生成器，并保持每个元素可拆除。运行时位置由 `plumb::seat` 解析；编译期非规则回退由 `plumb::seat::resource!` 携带。

## Invariants

### 形态

产品在 `plumb.toml` 的 `[identity] ns` 只命名一次，且等于仓库名。发布、Doctor 与后续身份读取都从这里取；`[release]` 不自带名字。`[layout]` 声明座位与文件；Rust 成员在 `crates/*`，规则、资产、Cookbook 与长帮助在 `crates/cli/{rules,assets,cookbook,help}`。未声明的仓库，Doctor 记为 blind；没有 `plumb.toml`，Guard 拒绝证明暂存树。

`[release.cargo]` 声明 Cargo 注册表与要发表的包。纯 `.sx` 产品声明 `[release.simplex]`（`bootstrap`、`seed`）：要求常规 `simplex.toml` 与 `apps/`，每个二进制对应 `apps/<binary>/main.sx`，seed 必须覆盖已声明目标且 URL/摘要形状固定，并禁止与 Cargo.toml / `[release.cargo]` 并存。`bootstrap = true` 还要求二进制名为 `simplex` 以及 `lemmas/cli/process.sx`。含根级 `simplex.toml`（`simplex.workspace/v1`）的受管工作区按 `deps.simplex-channel-admitted` 拒绝锁文件、模糊版本范围、`tools/` 目录、`tools` 键、受管容器外的 `members` 与 `tools` 布局席位，并要求外部四元组 `(scope, name, x.y.z, channel)` 处于组织受控命名空间与 `channel = "stable"`；`plumb guard` 自动推断无凭据只读 `guard/simplex`，将暂存树、稳定 `simplex` 生产者身份、`$SIMPLEX_HOME` 已验依赖印章与 `[release.specs]` 声明的远端 `specs.<ns>.<domain>` 世界摘要绑定进 `plumb.simplex-world/v2`，依次运行 `simplex format --check`、`simplex build` 与（存在远端规格时）零权限 `simplex specs .simplex/specs`，拦截格式漂移与 `{ ... }` 残桩并在结束后清理 `.simplex/`；铸造 `[release.simplex]` 发布标记时按 `release.simplex-seal-boundary` 仅消费候选与前一稳定树各自 `[release.simplex].lemmas` 所列发布席位的 `simplex.seal/v1` `api`/`abi` 指纹核验 `Y/Z` 演进语义。`[release].targets` 默认可覆盖 linux/macos/windows；无二进制的 Cargo 库可用它声明原生套件平台，不产生可执行档案。Windows 管理器可选 `[release.windows] scope`。OpenWrt 安置走 `[release.apk]`。

人读政策经级联进入。Radicula 拥有通用配置运行时与 derive。Plumb 提供前缀声明（锚点 crate 用 `#[plumb::config::prefix]`，非锚点可执行文件用 `#[plumb::config::prefix("<NS>")]`）、过渡双前缀查找 `plumb::config::migrated` 与环境查找。清单把注入的环境键写成目标产品派生的原样。

### Guard、Doctor 与 Ectropy

Guard 是暂存树证明，不是仓库工作流。Plumb 二进制携带 pre-commit 与 commit-message 钩子；`configuration install` 投影它们，Doctor 要求它们存在。证明状态落在 `PLUMB_HOME` 下，紧凑证明写入 Git 历史。落地与发布标记创建拒绝缺少该精确证明的树；未变的 action world 被复用，不启动进程。

Guard 权威是证明点名的生产者（`vX.Y.Z@commit`）
加上现行 Depot 配置世代（`<sha256>`）；`judge` 两者都精确匹配。
`plumb release authority --json` 打印运行二进制的
`{"producer": "vX.Y.Z@<commit>"}`。
Wharf 把该 producer 写入稳定封印的 `"guard"`，并从
`depot.plumb.perish.uk/channels/stable/configurations/latest.json`
独立解析浮动 `depot` 世代（经 `PLUMB_CONFIGURATION` 在 `ship.yml` 作业间钉住）。
`Authority::released()` 与 `Authority::stable()` 同时接受遗留
`{"producer", "depot"}` 与解耦 `{"producer"}` 封印；
省略时 fail-closed 解析浮动 Depot 世代。位置固定，仅单测可覆盖。
多权威调用方用 `Authority::among` 选取证明自身的权威再核验。

Guard 把解析后的 `PLUMB_CONFIGURATION` 与 Depot 标记转给 `guard/ectropy`，
使 Guard 与 Ectropy 评估同一不可变 Depot 世代；
对任何 `plumb.toml` 治理的仓库推断 `guard/ectropy`，不要求独立 `ectropy.toml`。
收敛期间，`doctor`、`guard`、`lock`、`dispatch` 与 `policy`
双读 `plumb.toml` 的 `[ectropy]`、`[sidecar]`、`[runseal]`
与过渡期独立 `<tool>.toml`；同一仓库两者并存则 fail-closed。
未声明的 Ectropy 政策保持未声明。
`plumb.toml` 无 `ectropy.toml` 时继承 Depot（`[ectropy]` fail-closed；
无独立 `word`/`vocabulary` 开关）。

`document.*` 要求根 `AGENTS.md` 七段骨架（`Question` 至 `Exit`）、
Markdown 白名单（根 `README`/`CREDITS`，`DESIGN.md` 须在 Authorities 引用；
magic 可引用配套证明手册；workshop 可在 Authorities 引用
`devices/`、`instances/`、`skills/workshop/` 后保留那些前缀下的 Markdown），
以及 `[identity]` 封域索引。
`strict` 阻断态将骨架、白名单与封域索引偏离判为 `out of true`（`transitional` 仅以 `noted` 警告）；嵌套 `AGENTS`/`ARCHITECTURE`/`CLAUDE` 始终 fail-closed。
Guard 复测稳定物：一次 `guard.packages.rollover` 重试；
运行中控制位移动发出 `guard.control.rollover`。
Guard 拥有租约、目标、注册表、前置与绑定；捕获不等于执行。

### Lock

Lock 绑定源、工具、展开与审查，拒绝过期、多余或未知证据。Linux 优先。pre-commit 在同一 Runseal 世界运行 `plumb guard`；基线或权威移动后要续期证明。浮动 Depot（`PLUMB_CONFIGURATION`）fail-closed。npm 受年龄/第三方限制，工具统一（无 Corepack），夹具惰性；鉴权禁止进入仓库代码，离线禁止凭据。

### 交付与 Auto

`crates/lib/src/forge/delivery/kernel.rs` 的窄 `delivery` 特性，
在已发布 Guard 权威下，从调用方提供的 Issue 与 pull 声明准备并复验精确候选，
并持有 `land` 与 Concord 共用的一条 squash 合并契约及其回读。
回读之后才按所推送 head 的租约删除分支，并保留、点名任何已移动的引用。
它没有 provider 客户端：调用方用自己的命令跑参数向量。
原生门仅在无 Plumb 治理的源与基线上接受调用方自有核验器，
并把原生证据绑到精确源树。
`revalidate` 重跑核验器；`confirm` 重复其余检查并只让门重算身份证据。
原生证据点名输入而不证明结果，故 `confirm` 本身不证明通过。
缺少或无效的 Guard 证明不会让 CLI 切到原生交付。Concord 消费该内核。
注册的 `follow` 只观察其自动化自有的 Auto Issue 与 pull，并做有界重试，
绑定写入者、回执、引用、pull、源与提供者，保留已移动、非空或未知之物；
普通 Issue 交付属于 Concord。仅仓库的 `land` 仍是独立显式面。

交付复用包含执行准备，不只业务构建。已证明的工作负载不得仅因绑定使用原生 runner 就获得无关构建前置。昂贵工作前检查可用前置；恢复保留已完成证据，只重试受影响的工作。

`plumb follow --verify SCOPE/NAME/VERSION/CHANNEL` 从显式提供的纯 Simplex 仓库暂存树读取 Lemma 依赖图。节点按依赖顺序验证，反向路径最长三跳。兼容声明共享 `x.y` 与频道，按数字取最大的 `z`。每个消费者在隔离工作树中运行 `simplex build --verify` 与已声明的外部规格，并用自己的精确坐标报告结果。

### 发布与 owed

`release` 只在发布线头上盖不可变标记。`ship` 把标记交给 Wharf，由 Wharf 出版所有介质。二者不是彼此的阶段。一条发布是一枚标记、一份封印，覆盖它所携带的全部可执行文件，因此 CLI 与其 server 一并发布。`[release.binary.<name>]` 可收窄目标并退出已安装管理器；安置（`deb`、带 chart 的 `oci`、`cfworker`）点名所携带之物。每个可执行文件绑定产品身份前缀；来自 `crates/api` 的 server 名为 `<product>-api`。

发布线由 `release open` 打开、`release close` 关闭。版本只升不降。
稳定标记留下义务，须在下一枚标记前清偿：
发行完成（`ship dispatch`，以 Wharf 的 `distribution.json` 为唯一权威）、
变更被 main 持有（包含而非祖先，因为 main 只接受 squash；
`release rejoin` 报告，落地该线变更即清偿）、
changelog 与声明的 skill 已 `depot consign`、线已关闭。
`command/operator/owed` 是义务表；每行点名规则、清偿命令与检测器。
`release owed` 报告之。
`release open`、`release stamp` 与 `ship dispatch`
在仍 owed 时通常拒绝更高版本。
`--successor GIT_BLOB` 认证来自 PerishLab/.github 受保护 main 的决定，
只接纳一枚立即补丁（或 `0.x` 的立即 `0.(minor+1).0`）
以及原发行仍 owed 时的第一枚 RC。
稳定晋升核验已完成的精确 RC；已完成的后继耗尽该决定。
清偿必有检测器，检测器必有清偿。

有发行记录时，记录单独说明发行进度：
`ship status` 读它，`ship dispatch --watch` 用它判断运行，
`release retract` 拒绝它显示任何公开物的标记。
无记录的标记按封印保守判断。
标记命名身份而非能力；读取历史标记并不授权今天生产其目标。
制品复用按实际构建输入与工具世界键控；
出版按该内容加上已验证标记与绑定实现键控。
仅身份变化不得重复未受影响的构建或证明。

### Depot

`depot consign` 寄存 changelog、skill、scene 与 configuration 世代；
configuration 维护浮动频道指针
`channels/{channel}/configurations/latest.json` 并支持显式回滚。
Scene 携带普通文件材料，不构成执行许可；执行语义归 Seatrial。
世代不可变、可寻址。
最新指针可移动，但每次移动都点名发布标记并使用条件回读。
产品用 `plumb.toml` 的 `skill = true` 声明是否欠 skill；
depot 源若不同于 `https://depot.<product>.perish.uk` 则自行声明，
没有中央产品目录。
changelog 与 skill 源树是调用方临时介质，经 `--dir` 显式传入，
绝不是仓库或 `PLUMB_HOME` 座位：`skills/*` 是退役座位，
skill 在上一世代之上为该次发布写成。
产品经自己的命令面消费 skill，精确世代与摘要绑定委托给 `plumb` 库。
已发布 skill 从不声称匹配二进制未提供的强制。
Wharf 是 Depot 与发行记录的唯一写入者。本仓库不携带工作流副本或发行密钥。

`plumb specs` 解析单元规格权威 `https://specs.<ns>.<domain>`。优先读 `[release.specs] source`；否则从 `[release] authority` 的 `releases.<ns>.<domain>` 换成 `specs`，再缺省 `https://specs.<ns>.perish.uk`。凭证席位 `PLUMB_SPECS_*` 用 `If-None-Match: *` 只创建写入 `.sx` 档案与 sha256 seal；同一键上的不同字节 fail-closed，相同摘要与 generation 重放成功。`lodge --retire` 支持混合包与纯墓碑退役（`--dir` 可选），`lodge --bind` 按正整数 `u64` 数值升序规范化写回 `[release.specs.issues]` 并拒绝旧标量 `issue`/`generation`。无写凭证的 `pull` 以 HTTPS GET 取得 standing `vX.Y.Z` 基线、已合入的 pre-release overlay 序列，以及按数值升序叠加的 `[release.specs.issues]` 在途 generation（跨单触碰同路径时确定性拒绝），逐项校验 sha256，落入 `$SIMPLEX_HOME/cache/specs`（未设置时为 `$HOME/.simplex/cache/specs`）。再次拉取已缓存的不可变摘要不再发起 GET；缓存索引在 `--refresh` 见到新 overlay 时可以替换，对象字节保持只创建。overlay 按基线版本分键（`v1/<ns>/overlays/<version>/<sequence>.json`）。`fold` 聚合基线、overlay 与 `[release.specs.issues]` 在途变更和墓碑（跨单同路径冲突同样拒绝）：`Z` 补丁禁止退役与 `--audit`；`Y` 与 `X` 演进带非空 `--audit` 可合法退役并写入基线 `folded.retired` 审计记录；`fold --bind` 更新 `[release.specs].version` 并原子清空 `[release.specs.issues]`。新基线从空序列开始，不重放上一基线的 overlay。

Guard 和无显式版本的 `plumb specs pull` 共同读取 `[release.specs]`。已缓存的完整世界经 seal、归档及成员摘要复验后离线水合；通过浮动指针解析的版本随该世界保留，`plumb specs pull --refresh` 重新观察指针和 overlay。Doctor 与 Guard 拒绝退役的 `[simplex.specs]`，迁移步骤见 `plumb cookbook release.spec-declared`。Guard 的 `plumb.simplex-world/v2` 绑定有效依赖闭包中每个 Lemma 的单一坐标，兼容声明取最大补丁版本，并拒绝不兼容的坐标与超过三跳的外部依赖链。

### 配置、观测与状态

有状态工具只保留一个 data home，按四层配置解析；终局形态从声明身份派生。
一次 CLI 运行一次观测：`plumb::observation`（特性 `observation`）
记录 `cli.start`，再记录带退出码的 `cli.finish`；
非零退出时 `<producer>.fault` 角色持有该次运行记下的第一个故障码。
共享观测只在 start 记录上绑定 Locus 的父链收集器。
故障是 `'static` 稳定标识（Cookbook 码、目录规则 id 或拒绝种类），
从不是消息文本、参数或路径。
每个 `Run` 拥有自己的引擎、上下文与故障。
`Run::open` 接受产品的 Locus Hook，配置或构造错误不打印；
禁用或缺失配置返回 `Ok(None)`。
机器状态可重写：机器写的记录落在工具 data-home 的 state 目录下，
点名形状版本，拒绝未知版本。
状态写入落在目标旁并整体替换。
对受管路径动手需要注册表记录与路径内点名该工具的标记。
包 subprocess 通过捕获的 `config::Execution` 绑定解析并核验工具。
匿名公共 bucket GET 使用固定十秒全局截止；
404 保持为缺失，其余不可读或状态失败为拒绝；
成功读字节本身不授予真实性或发行许可。

### Instance

`plumb::instance` 与 `plumb instance --json` 共用一份实例身份契约。
有声明用声明，否则读现有 SSH Ed25519 主机公钥。
层序为 `--instance-id`、`PLUMB_INSTANCE_ID`、
`PLUMB_HOME/plumb.toml` 的根键 `instance_id`、主机密钥；
级联声明它们，优先级只由 Plumb 拥有。
`plumb.instance/v1` 的 `source.kind` 点名获胜层：
`argument`、`environment`、`configuration` 或 `ssh-host-key`。
声明是不要求格式的不透明字符串；
空值、首尾空白、控制字符或超过 512 字节大声拒绝；
无效的获胜层从不回退。
该值标注实例如客户端上下文，不是占有或权威。
发现属于此处，不属于 workshop 或其他消费者。

### Brand、Lane 与 Windtun

Crest 拥有品牌几何、调色与受支持的图像变体。
显式 `[brand]` 表激活现行源/Guard 消费契约。
读取器发现 `apps/*` 的 Svelte/Vite 应用，不假定每个应用都叫 web。
默认 HTML 载体要求实际生成 HTML 中的已注册 `data-crest` 图像。
`mode="views"` 只限定标准 Design Views 引导。
Svelte 编译调用必须真实、唯一且无参。
构建后核验器比较已安装 Crest/Design 文件与正式档案。
该有界证据不证明任意图像语义、浏览器外观、运行时请求覆盖或全域激活。

Schema2 保留选择/操作证据的规范字节。
Schema3 确认链接一个不可变的原未知、一个不同的新公共 Authorization Reference，
以及一次精确的已应用变更观测。
通用类型绑定引用与所供观测；它们不认证授权回执、观测者或现场写入空闲。
消费者必须在自备权威下独立取回并核验新的公共回执。

`windtun` 公共声明保持无 services 的 v1 形态。
最多四个 `[windtun.services.<product>]` 条目走 declaration/v2 与 pass/v2，
共享已声明执行镜像。
`windtun check` 选择官方仓库与非稳定标记，
绑定精确注解 Git 标签、源与清单、现行受保护 Wharf 核验器要求与实际档案字节；
晋升始终为 false。
现行范围是 Linux x86_64、已记录的单产品组合与 GHCR 运行时镜像。
发行语义基础读取现行受保护 Wharf 要求与精确原生审查声明；
它不在 open、stamp 或 ship 中启用语义门。
世界绑定审查 v2 把 before、候选与原家族锚点
作为分开的 snapshot/world 摘要对来命名。
保留历史检查点绑定原已采纳稳定版、精确仓库、前驱与累积标记/源保留。

规则资源在 `crates/cli/{rules,assets,cookbook,help}`。
已发布二进制 fail-closed 消费浮动最新 Depot
（缓存在 `PLUMB_HOME/depot/generations/<sha256>`）
或 Wharf 钉住的 `PLUMB_CONFIGURATION`；
未绑定的开发/候选构建使用本地 `crates/cli/rules/`，
避免自托管 PR 在 `covered(&held)` 上死锁。
`catalog.toml` 说每条规则要求什么，`taxonomy.toml` 说它归档在哪些词下，
`atoms/` 是机制作出的判断，`suites/` 只按 `rule://<atom>/<member>` 选择、不断言。
停止被判定的规则离开目录。
调试构建才在显式 `PLUMB_HOME` 下读规则覆盖；
覆盖会移动规则摘要，故在其下作出的证明从不能对已发布二进制核验。

### Gaps

- `crates/lib/src/forge/delivery/kernel.rs` 携带共享 squash 交付内核与合格原生门 API。布局尚未声明其座位。
- `apps/web` 是已构建的 Svelte 标本。其座位未声明锚，应用锚的取得条件仍开放。

## Non-goals

Plumb 作为 CLI 旅行到下游仓库。下游反馈以这里的 Issue 为准。Wharf 单独写入 Depot 与发行记录。Seatrial 拥有 scene 执行。Ectropy 拥有 AST 与词汇法律。Concord 拥有 Issue 交付与 worktree 编排。

## Authorities

- 被判定的源拥有行为与架构。GitHub Issue 与 pull request 拥有变更背后的决定、范围与验收证据。
- 命令 `--help` 拥有用法。`plumb cookbook` 拥有需要补救步骤的 finding 的有界恢复。错误、状态与审计输出拥有当前操作证据。
- Depot 产品 Skill 是耐久入口与承诺。`release.skill = true` 声明其受管交付。
- 本章程拥有仓库特定的交付约束。可判定规则放进规则集，配置细节放在键旁，有界工作放进对应 Issue。

`crates/cli/{rules,assets,cookbook,help}` 是 Plumb 的受管资源。散文契约被携带，从不内联进字面量。

## Verification

暂存预定树并运行 `ectropy .`，须打印 `clean`。CI 以 fail-fast 顺序跑完整仓库 Guard。运行 `cargo test --workspace`，用 `cargo build --bin plumb` 构建，并要求 `./target/debug/plumb doctor .` 零 finding。用 `runseal :liberte ./target/debug/plumb guard` 与 `runseal :liberte plumb guard` 在候选权威与已安装权威下核验暂存树。

## Exit

封域超出规范概念预算时拆分。一个概念有两个主权所有者、或其边界反复同步演化时融合。转移责任时一并转移权威与可重复核验。宿主吸收某能力或其过渡期满时退役该能力。规范条件见 [封域章程](https://github.com/PerishLab/.github/blob/main/governance/bailiwick.md#boundary-change)。
