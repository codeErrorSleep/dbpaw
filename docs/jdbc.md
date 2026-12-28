# 通用 JDBC 连接

DbPaw 桌面端可以使用本机的 JDBC 驱动。原生驱动不需要 Java。JDBC 配置保存在用户主目录，新增配置无需重新编译应用。

## 从预设新建连接

1. 打开“新建连接”，在“JDBC 数据库预设”选择带有 JDBC 标记的数据库。下方原生数据库入口保持可用。
2. 输入主机、端口和数据库名。Oracle 使用服务名，H2 预设使用内存库，只需数据库名。检查自动生成的 URL，在独立的账号、密码字段中输入凭据。
3. 如果缺少 Java 17+ 或对应版本的驱动，点击“一键安装缺失组件”。DbPaw 只安装缺少的组件。驱动按 Maven 坐标匹配，并通过本地校验记录核对文件。旧缓存首次使用可能需要联网核验。
4. 点击“测试”验证连接，或点击“连接”保存。测试结束后自动移除临时配置。每个新连接使用独立的配置名，后续可在编辑连接时打开驱动管理中心调整 URL。

如需使用本地 JAR 或其他驱动，请选择通用 JDBC 入口。

### 国产数据库预设

| 预设 | 初始 URL | 驱动坐标 |
|---|---|---|
| 达梦 | `jdbc:dm://localhost:5236` | `com.dameng:DmJdbcDriver8:8.1.5.45` |
| 人大金仓 | `jdbc:kingbase8://localhost:54321/test` | `cn.com.kingbase:kingbase8:9.0.1` |
| OceanBase | `jdbc:oceanbase://localhost:2881/test` | `com.oceanbase:oceanbase-client:2.4.19` |
| openGauss | `jdbc:opengauss://localhost:5432/postgres` | `org.opengauss:opengauss-jdbc:7.0.0-og` |

请按实际部署修改端口、数据库和登录账号。达梦的模式名可留空，填写后会生成 `?schema=模式名`。OceanBase 预设使用直连端口，经过代理时请改成对应的代理端口。openGauss 使用提供 `org.opengauss.Driver` 的 `-og` 包。

## 高级连接属性

在新建连接或驱动管理中心展开“JDBC 高级连接属性”。每行写一个 `key=value`，例如 PostgreSQL 的以下两项。

```text
ApplicationName=DbPaw
connectTimeout=10
```

DbPaw 将这些值作为 Java Properties 传给驱动，保留第一个等号之后的内容。可配置最多 64 个属性，键名不区分大小写查重。各厂商支持的键和单位不同，同一项请只在 URL 或属性中设置一次。属性以明文写入本机配置。程序会拒绝常见凭据字段，请勿在属性里填写任何秘密，账号和密码使用连接表单。

## 自定义 Maven 镜像

展开“Maven 仓库”，输入可信的 HTTPS 仓库根地址，点击“应用镜像”。仓库需要允许匿名读取 JAR 和相应的 `.jar.sha1`。地址不能含账号、密码、查询参数或片段。校验文件来自同一个仓库，必须信任该仓库提供的可执行代码。

镜像设置对本机新下载的 JDBC 驱动生效，保存在 `~/.dbpaw/jdbc/maven-repository.txt`。各镜像缓存分别位于 `~/.dbpaw/jdbc/mirrors/` 的独立子目录。切换镜像会重新检查所选预设，不会改写已保存的连接或删除文件。自定义镜像不可用时可点击“恢复 Maven Central”。JRE 下载源保持不变。

## 通过驱动管理中心连接

1. 在桌面端选择“新建连接 → JDBC → 管理驱动”。
2. 查看 Java 运行时。已有 Java 17+ 可直接使用。缺少运行时时点击“安装 JRE 21”，DbPaw 从 Adoptium 获取与系统和架构匹配的 Temurin 21，校验 SHA-256 后安装到 `~/.dbpaw/jdbc/temurin-21`。不会改写系统 Java 或环境变量。查找顺序为 DbPaw 托管目录、`JAVA_HOME/bin/java`、PATH。
3. 选择“新建配置”，填写配置名，例如 `h2_dev`。可选 H2、PostgreSQL、MySQL、MariaDB、Oracle、SQL Server、IBM Db2、达梦、人大金仓、OceanBase、openGauss 或自定义。按目标数据库修改 JDBC URL。首次体验可直接保留 H2 的内存库地址。
4. 点击“下载并使用”。DbPaw 默认从 Maven Central 下载指定版本的单个 JAR，核对仓库 SHA-1 校验值并缓存到 `~/.dbpaw/jdbc/maven`。回到连接表单后输入用户名和密码，测试并保存。使用 H2 时可填写用户名 `sa`，密码留空。
5. 在同一个连接中逐条执行以下 SQL。刷新侧边栏，在 PUBLIC 下查看 DEMO 表。

```sql
CREATE TABLE demo (id BIGINT PRIMARY KEY, label VARCHAR(50));
INSERT INTO demo VALUES (1, 'DbPaw');
SELECT * FROM demo;
```

### SQL 编辑器的事务与超时

同一保存连接的 SQL 标签页共享一个 JDBC 会话。工具栏显示连接状态、JDBC 自动提交模式和查询超时。状态每 3 秒从本地连接池读取，显示最近已知状态，不额外访问数据库，也不会因打开编辑器而持续重连。

1. 默认沿用 JDBC 驱动的提交模式，通常为自动提交。要一起提交多条语句，请在执行第一条语句前点击“切换为手动提交”。手动模式下表格编辑无法保存。
2. “提交”和“回滚”对该连接所有标签页生效，确认后仍保持手动模式。如果确认期间另一个标签执行了 SQL，请重新检查后再操作。
3. “回滚并恢复自动提交”会舍弃未提交的修改。要保留修改，请先提交。部分数据库的 DDL 会隐式提交，不能依赖回滚撤销。指示器显示 JDBC 的提交模式，不能推断通过 SQL 启动的事务或未提交的行数。
4. 查询超时按秒填写并点击“应用”。0 使用驱动默认值，1–110 通过 JDBC Statement.setQueryTimeout 设置，作用于当前会话后续的编辑器 SQL。驱动支持程度各异，原有 120 秒通信上限仍生效。超时后请核对执行结果和事务状态，按需回滚。
5. 使用工具栏进入手动模式后，原会话异常丢失会阻止在替代会话中继续执行编辑器 SQL。核对数据库实际状态后，在编辑器中主动连接并重新设置模式与超时。断开、退出或更换驱动都不能保留原事务。

### 保活与断线恢复

- 已保存的 JDBC 会话每 60 秒尝试一次健康检查，忙碌时跳过。健康的 JDBC 会话不再按通用的 5 分钟空闲阈值回收。使用完毕请右键单击已连接的 JDBC 节点，选择“断开 JDBC 连接”并确认，以释放 Java 进程和隧道。
- 开始下一项操作前，DbPaw 检查 Java 进程。距离上次响应已满 30 秒时还会探测数据库连接。驱动不支持 JDBC `isValid` 时只能检查本地连接关闭状态。
- 如果仅浏览过元数据或表格，发现断线后可在发送请求前自动重建连接。执行过自定义 SQL 的会话可能包含事务、临时表或会话变量。检测到这类会话丢失时，本次请求会停止并提示，自动提交模式下下一次请求使用新会话。请核实事务状态并恢复必要的设置。
- 已发出的语句和表格写入不会自动重放。执行过程中断线时，请先核对实际结果，再决定是否重试。
- H2 内存库的数据只在该进程存活期间保留。测试连接使用临时会话。断开、升级驱动、退出或进程异常终止后，重连无法恢复原来的内存数据。

## 安装进度与重试

新建连接和驱动管理中心会显示获取文件信息、下载、校验和解压进度。仓库未提供文件大小时显示已下载的 MiB。每次请求最多尝试三次，重试时会从头下载。Maven Central 的主地址是 `repo.maven.apache.org`，第二次尝试使用 `repo1.maven.org`。JRE 仍从 Adoptium 和 GitHub 下载。

临时网络错误、传输中断和部分 HTTP 错误会触发重试。服务端明确要求等待、文件超出限制或校验失败时停止，请稍后手动重试。已通过本地校验的 JAR 在两个入口均可离线复用。此处的重试只适用于下载。

## 修改配置与离线使用

- 可在“已有配置”中选择、修改和删除。保存修改会断开所有引用该配置的会话，请先完成事务。已有连接引用的配置不能删除。删除配置不会删除缓存。
- 升级时先选中已有配置，在“切换驱动版本”填写目标版本号，检查变更提示，点击“下载并使用”。同一 Maven group 和 artifact 的旧版本会在原位置替换，其他依赖和本地 JAR 保留。修改共享配置会影响引用它的所有连接。
- 要回退，在“本地驱动缓存”选择原版本并点击“校验并使用”。要释放磁盘空间，选择不再使用的版本，点击“卸载此版本”并确认。卸载只删除当前仓库对应的缓存 JAR 和校验文件。已保存配置引用的版本受保护。如存在无法读取的配置，请先修复。
- “本地驱动缓存”列出 Maven 缓存里的版本、单个文件大小和总大小。选择版本后会填入坐标，点击“校验并添加”或“校验并使用”。选择版本不会更改驱动类和 URL，请确认与当前预设匹配。此列表不扫描外部 JAR，也不会自动删除文件。
- Maven 坐标格式为 `group:artifact:version`。如需多个依赖，逐个输入并点击“下载 JAR”。不自动解析 POM 或传递依赖。更换版本前先从列表移除旧版。
- 离线时可选择“添加本地 JAR”并使用已有 Java 17+。只加载自己信任的文件。驱动管理中心不会显示含常见明文密码参数的旧配置。
- 旧版 JSON 配置继续可用。手动管理时可将下面的内容保存为 `~/.dbpaw/jdbc/h2.json`，并把对应的 JAR 放到同一目录。

```json
{
  "class": "org.h2.Driver",
  "url": "jdbc:h2:mem:dbpaw",
  "jars": ["h2-2.3.232.jar"]
}
```

## 换用其他数据库

每个目标使用一个独立配置。例如 `~/.dbpaw/jdbc/pg_dev.json` 对应配置名 `pg_dev`。按实际文件名、地址、数据库和 TLS 要求修改示例。

```json
{
  "class": "org.postgresql.Driver",
  "url": "jdbc:postgresql://localhost:5432/example",
  "jars": ["postgresql.jar"]
}
```

- 配置名允许 1 到 80 个英文字母、数字、下划线或短横线。应用复用连接记录的 `host` 字段保存配置名。URL 中的数据库是固定的，切换目标请创建另一份配置。
- `jars` 可列出多个本地 JAR。支持绝对路径和相对于配置目录的路径。Windows 示例为 `C:/drivers/vendor.jar`。
- 只使用可信的驱动和配置。JAR 会以当前用户权限执行代码。独立进程不提供安全沙箱。账号密码填写在连接表单中，不要写入 URL。导出连接不会打包本机配置或 JAR。
## SSH 隧道和代理

在连接窗口选择 SSH、HTTP CONNECT 或 SOCKS5 中的一种，填入跳板机或代理的地址和凭据。JDBC URL 仍填写数据库实际地址和端口。DbPaw 只在启动代理进程时将目标改为本地转发端口，关闭连接时释放监听。配置文件不会被改写。

- 支持上表网络数据库预设所用的驱动类和单主机 URL，要求显式端口。H2 内存库使用直连。多地址、故障转移、服务发现、未知驱动和未列入允许清单的高级参数会被拒绝，不会回退到直连。
- TLS 仍由 JDBC URL 和驱动属性控制。转发后驱动看到的主机名是 127.0.0.1。启用证书主机名校验时，应使用厂商支持的证书名称配置。不要关闭证书校验来解决名称不匹配。
- 手动修改配置文件后请断开并重连。

## 能力范围

- 每个已连接的配置使用一个 Java 进程和一个常驻 JDBC 会话。表格写入会临时打开另一个连接。请求串行处理，同一连接的标签页共享会话。请勿在多个标签页并行管理事务。
- 支持执行单条 SQL、读取第一个结果集或受影响行数、浏览当前 catalog 的表和视图、字段、主键、索引、外键。元数据覆盖取决于厂商驱动。
- SQL 直接交给 JDBC 执行。结果超过 10,000 行会报错，请在查询中显式限制范围。响应上限为 64 MiB，Java 堆上限为 256 MiB。大字段可能更早耗尽内存。BIGINT、DECIMAL、时间等以文本传递，二进制以 Base64 传递。
- 表格支持分页、条件过滤和多列排序。有完整主键元数据的表可以直接增删改。可在表结构面板查看和复制 DDL。
- 连接启动超时 30 秒，单次代理请求超时 120 秒。进程中断或超时时，写入可能已生效。DbPaw 不会自动重放，请核实结果后再操作。驱动错误仅返回 SQLState 和厂商错误号，以免泄露连接信息。

## 表结构与 DDL

- 字段列表显示驱动提供的类型、常见字符长度、数值精度与小数位、可空性、默认值、主键和字段注释。驱动未提供注释时该列留空。
- 索引按 JDBC 返回的列序号排列。类型显示为 `CLUSTERED`、`HASH` 或 `OTHER`，其中 `OTHER` 表示 JDBC 没有提供更具体的分类。外键面板显示引用列、更新规则和删除规则。
- MySQL 和 MariaDB 使用 `SHOW CREATE TABLE` 读取原生 DDL。其他驱动根据 JDBC 元数据生成带 `JDBC metadata preview` 标记的普通表 DDL，包含可识别的复合主外键和索引。H2、PostgreSQL、Oracle、Db2 和 openGauss 还会生成驱动返回的字段注释。
- 参考 DDL 不保证保留自增、生成列、检查约束、索引方向、部分索引、表达式索引或存储选项。视图不按普通表还原。面板和 SQL 导出使用同一份 DDL，迁移前请核对原库定义。

## 表格查询

在工具栏的 WHERE 框输入 `status = 'active' AND id BETWEEN 10 AND 99`，在 ORDER BY 框输入 `created_at DESC, id ASC`。两个框都可以省略开头的关键字。开启总数统计后，显示的是符合筛选条件的行数。

- 筛选支持单列与字面量比较、`LIKE`、`IN`、`BETWEEN`、`IS NULL` 及其否定形式，可用括号和 `AND`、`OR` 组合。字符串用单引号，如 `name = 'O''Reilly'`。值通过 JDBC 参数绑定。函数、子查询等复杂表达式请在 SQL 编辑器中执行。
- 排序最多指定 32 列，每列可选 `ASC` 或 `DESC`，默认升序。工具栏排序优先，清空后使用表头排序。原生分页会在排序末尾补齐可读取的主键列。没有唯一排序依据时，跨页顺序可能变化。
- H2、MySQL、MariaDB、PostgreSQL 和 openGauss 使用 `LIMIT/OFFSET`。Db2、Oracle 12 及以上和 SQL Server 2012 及以上使用 `OFFSET/FETCH`。
- 通用方言、达梦、人大金仓、OceanBase、上述旧版 Oracle 和 SQL Server，以及缺少排序列和主键的 SQL Server 表，使用游标跳过前面的行。筛选和指定的排序仍由数据库执行，深分页成本较高。

## 表格写入

双击单元格修改值，或添加草稿行，点击保存后刷新数据。新增行留空的列使用数据库默认值，输入 NULL 表示空值。删除时先选中行并确认。更新和删除按原始主键定位，支持复合主键。缺少主键的表保持只读。

每次保存或确认删除使用相同的驱动、凭据和转发通道，另开一个短连接，避免提交编辑器事务。仅适用于支持事务的普通表，依赖临时表或会话设置的操作请在 SQL 编辑器内完成。驱动会检查列名和完整主键，按列类型绑定参数。每行应恰好影响一条记录，否则尝试回滚整批。单批最多 10,000 项、16 MiB。若超时或断开，先刷新核对再决定是否重试。

## 取消 SQL 查询

在已保存的 JDBC 连接中执行 SQL 时，点击编辑器工具栏的“取消查询”。取消只针对当前连接和本次执行的 ID。同一连接上尚在等待执行的请求可直接移出队列，已提交的语句通过 JDBC `Statement.cancel()` 请求中止。

取消依赖厂商驱动。DbPaw 最多等待 5 秒确认，驱动未确认时仍会接收原查询的实际结果。取消不会主动重启 Java 进程，也不会自动重放语句。取消与回滚是两个不同的操作，写入可能已生效。使用事务时请检查当前事务状态，再决定是否回滚。

## 连接失败时如何排查

测试连接时，DbPaw 会根据驱动提供的错误类型显示处理建议。向管理员反馈时可提供 SQLState 和厂商错误码，请勿发送密码或含凭据的 URL。

| 现象 | 建议 |
| --- | --- |
| 驱动或配置不可用 | 在驱动管理中确认配置名、驱动类名、JAR 及依赖文件，必要时重新安装。 |
| Java 无法启动或版本不兼容 | 安装托管 JRE 21，或检查 JAVA_HOME、执行权限和驱动所需的 Java 版本。 |
| 域名解析失败、连接超时或中断 | 检查主机名、端口和服务状态。使用 VPN、代理或 SSH 隧道时检查转发配置。 |
| 认证失败 | 核对登录账号、密码及账号访问权限，确认连接到了目标实例。 |
| TLS 证书校验失败 | 核对主机名、证书链和 Java 信任库。仅出现 08S01 时先排查通信链路。 |

## 开发验证

从源码构建 Rust 核心需要 JDK 17+ 的 `javac`，构建时会把代理编译为 Java 17 字节码并嵌入应用。安装包用户只需 JRE。在仓库根目录运行。H2 测试使用临时目录，无需改动用户配置。

```sh
cargo check --manifest-path src-tauri/Cargo.toml -p dbpaw-core
cargo test --manifest-path src-tauri/Cargo.toml --workspace --lib
IT_DB=jdbc-h2 H2_JAR=/path/to/h2-2.3.232.jar bun run test:integration
```


H2 命令适用于 macOS 和 Linux。请提供可信的本地 JAR。脚本使用临时 HOME 和独立 SQLite 库，依次验证驱动、临时连接、保存连接、跨 catalog 视图共享会话、排队和执行中的查询取消、替换配置后的断开重连。测试结束后删除临时目录。无需 Docker。

GitHub Actions 的 CI 支持手动选择 `h2` 或 `full`。前者下载并校验固定版本的 H2，后者额外验证托管 JRE 和下面的四库 Docker 流程。日常推送和拉取请求不会触发联网集成测试。

以下测试会在临时目录联网下载 H2 与 Temurin 21，并用托管运行时执行查询。

```sh
cargo test --manifest-path src-tauri/Cargo.toml --locked --workspace --lib managed_runtime_and_maven_roundtrip -- --ignored --test-threads=1
```

### 镜像与厂商驱动验证

下列命令使用临时目录。第一项通过自定义 HTTPS 仓库下载 H2 并验证缓存隔离。第二项下载四个国产数据库预设的实际 JAR，用 JDK 分别加载驱动并调用 `acceptsURL`，不连接数据库服务器。

```sh
cargo test --manifest-path src-tauri/Cargo.toml --locked --workspace --lib custom_mirror_roundtrip -- --ignored --test-threads=1
cargo test --manifest-path src-tauri/Cargo.toml --locked --workspace --lib vendor_preset_urls -- --ignored --test-threads=1
```

### 四库 Docker 回归

```sh
IT_DB=jdbc bun run test:integration
```

需要本机 Docker、JDK 17+ 和 Maven Central 网络访问。测试按顺序启动 MySQL 8.4、MariaDB 11、PostgreSQL 16 和 SQL Server 2022 Developer，最后一项在 ARM 主机上需要支持运行 linux/amd64 镜像。测试只使用临时容器，端口随机绑定到 127.0.0.1，不支持 IT_REUSE_LOCAL_DB=1。

测试与驱动管理中心共用 `src/lib/jdbc-presets.json`。每个用例下载预设 JAR，在临时目录保存配置，再检查连接、增删改查、主外键、索引、分页、条件过滤、多列排序、过滤后总数、中文、NULL、大整数精度、SQL 出错后的会话和关闭行为。

PostgreSQL 用例额外验证 HTTP CONNECT 转发，并验证中止 `pg_sleep` 后在原连接继续执行 SQL。SQL Server 用例先确认默认配置拒绝容器的自签名证书，再仅对临时容器设置 `trustServerCertificate=true` 执行读写。遇到证书校验失败时，请检查主机名、证书链和 Java 信任库。单独的 SQLState 08S01 不能确定故障原因。
