import java.io.*;
import java.sql.*;
import java.util.*;
import static java.nio.charset.StandardCharsets.UTF_8;

// One connection per process. Only the protocol writer owns stdout.
class DbPawJdbc {
    private final Connection db;
    private final DatabaseMetaData meta;

    DbPawJdbc(Connection db) throws SQLException {
        this.db = db;
        this.meta = db.getMetaData();
    }

    static String[] read(BufferedReader in) throws IOException {
        String line = in.readLine();
        if (line == null) return null;
        return Arrays.stream(line.split("\t", -1))
            .map(s -> new String(Base64.getDecoder().decode(s), UTF_8))
            .toArray(String[]::new);
    }

    static void json(StringBuilder buf, Object value) {
        if (value instanceof Map<?,?> map) {
            buf.append('{');
            for (var e : map.entrySet()) {
                json(buf, e.getKey());
                buf.append(':');
                json(buf, e.getValue());
                buf.append(',');
            }
            if (!map.isEmpty()) buf.setLength(buf.length()-1);
            buf.append('}');
        } else if (value instanceof Collection<?> list) {
            buf.append('[');
            for (var item : list) {
                json(buf, item);
                buf.append(',');
            }
            if (!list.isEmpty()) buf.setLength(buf.length()-1);
            buf.append(']');
        } else if (value == null || value instanceof Boolean || value instanceof Number) {
            buf.append(value);
        } else {
            buf.append('"');
            String s = value.toString();
            for (int i=0; i<s.length(); i++) {
                char c = s.charAt(i);
                if (c == '"' || c == '\\') buf.append('\\').append(c);
                else if (c < 32) buf.append(String.format("\\u%04x", (int)c));
                else buf.append(c);
            }
            buf.append('"');
        }
    }

    static void reply(DataOutputStream out, Object result) throws IOException {
        var buf = new StringBuilder();
        json(buf, result);
        byte[] bytes = buf.toString().getBytes(UTF_8);
        out.writeInt(bytes.length);
        out.write(bytes);
        out.flush();
    }

    static Map<String,String> failure(Exception e) {
        if (e instanceof SQLTimeoutException) return Map.of("timeout", "true");
        // Vendor exceptions can contain the URL, SQL or credentials.
        String detail = e instanceof SQLException sql
            ? "SQLState " + sql.getSQLState() + " (" + sql.getErrorCode() + ")"
            : e.getClass().getSimpleName();
        Throwable cause = e;
        for (int depth = 0; cause != null && depth < 16; depth++, cause = cause.getCause()) {
            if (cause instanceof java.security.cert.CertificateException
                    || cause instanceof java.security.cert.CertPathBuilderException
                    || cause instanceof java.security.cert.CertPathValidatorException) {
                return Map.of("connectionFailure", "TLS certificate validation failed. " + detail);
            }
        }
        if (e instanceof SQLException sql && Objects.toString(sql.getSQLState(), "").startsWith("08")) {
            return Map.of("connectionFailure", detail);
        }
        return Map.of("failure", detail);
    }

    // Only allow diagnostic categories and SQL codes across the process boundary.
    // Exception messages may contain credentials, URLs and connection properties.
    static Map<String,String> openingFailure(Throwable error) {
        String state = error instanceof SQLException sql ? Objects.toString(sql.getSQLState(), "") : "";
        String reason = "unknown";
        int depth = 0;
        for (Throwable cause = error; cause != null && depth++ < 16; cause = cause.getCause()) {
            if (cause instanceof java.security.cert.CertificateException
                    || cause instanceof java.security.cert.CertPathBuilderException
                    || cause instanceof java.security.cert.CertPathValidatorException) {
                reason = "certificate";
                break;
            }
            if (cause instanceof UnsupportedClassVersionError) reason = "java";
            else if (cause instanceof ClassNotFoundException || cause instanceof LinkageError) reason = "driver";
            else if (cause instanceof java.net.UnknownHostException) reason = "dns";
            else if (cause instanceof java.net.SocketTimeoutException || cause instanceof SQLTimeoutException) reason = "timeout";
            else if (cause instanceof java.net.SocketException && reason.equals("unknown")) reason = "network";
            else if (cause instanceof SQLInvalidAuthorizationSpecException) reason = "auth";
            else if (cause instanceof javax.net.ssl.SSLException) reason = "tls";
        }
        if (reason.equals("unknown")) {
            if (state.startsWith("28")) reason = "auth";
            else if (state.startsWith("08")) reason = "network";
        }
        String detail = "";
        if (error instanceof SQLException sql) {
            int code = sql.getErrorCode();
            if (state.matches("[A-Z0-9]{5}")) {
                detail = "SQLState " + state + " (" + code + ")";
            } else if (code != 0) {
                detail = "Vendor code " + code;
            }
        }
        return Map.of("openingFailure", reason, "detail", detail);
    }

    public static void main(String[] args) throws Exception {
        var out = new DataOutputStream(System.out);
        System.setOut(System.err);
        var in = new BufferedReader(new InputStreamReader(System.in, UTF_8));
        String[] config = read(in);
        var props = new Properties();
        for (int i = 4; i < config.length; i += 2) {
            props.setProperty(config[i], config[i + 1]);
        }
        if (!config[2].isEmpty()) props.put("user", config[2]);
        if (!config[3].isEmpty()) props.put("password", config[3]);
        boolean ready = false;
        try {
            Class.forName(config[0]);
            try (Connection db = DriverManager.getConnection(config[1], props)) {
                var agent = new DbPawJdbc(db);
                agent.writeUrl = config[1];
                agent.writeProperties = props;
                reply(out, true);
                ready = true;
                agent.serve(in, out);
            }
        } catch (Exception | LinkageError e) {
            if (!ready) reply(out, openingFailure(e));
        }
    }

    private String writeUrl;
    private Properties writeProperties;
    private String activeId;
    private Statement activeStatement;
    private boolean cancelRequested;
    private int querySeconds;
    private Integer originalQuerySeconds;

    boolean control(String action, String value) throws SQLException {
        switch (action) {
            case "mode": break;
            case "timeout":
                // Reset drivers that apply a statement timeout to the whole session.
                int seconds = Integer.parseInt(value);
                try (var probe = db.createStatement()) {
                    if (originalQuerySeconds == null) originalQuerySeconds = probe.getQueryTimeout();
                    probe.setQueryTimeout(seconds == 0 ? originalQuerySeconds : seconds);
                }
                querySeconds = seconds;
                break;
            case "manual":
                if (!db.getMetaData().supportsTransactions())
                    throw new SQLFeatureNotSupportedException("Transactions unavailable", "0A000");
                db.setAutoCommit(false);
                break;
            case "commit": db.commit(); break;
            case "rollback": db.rollback(); break;
            case "auto":
                // JDBC setAutoCommit(true) implicitly commits pending changes.
                db.rollback();
                db.setAutoCommit(true);
                break;
            default: throw new IllegalArgumentException();
        }
        return db.getAutoCommit();
    }

    // Rust serializes ordinary operations. Only cancellation may overlap a
    // running statement. Clear the target before publishing its final reply.
    void serve(BufferedReader in, DataOutputStream out) throws IOException {
        // A replacement worker cannot recover a lost reply. Close the protocol
        // pipe on fatal errors so the parent never waits on an abandoned request.
        var worker = java.util.concurrent.Executors.newSingleThreadExecutor(task -> {
            var thread = new Thread(task, "jdbc-worker");
            thread.setUncaughtExceptionHandler((t, error) -> Runtime.getRuntime().halt(1));
            return thread;
        });
        try {
            while (true) {
                String[] req = read(in);
                if (req == null) return;
                if ("cancel".equals(req[0])) {
                    cancel(req[1]);
                    continue;
                }
                synchronized (this) {
                    activeId = "query".equals(req[0]) && req.length == 3 ? req[2] : null;
                    cancelRequested = false;
                }
                worker.execute(() -> {
                    Object result;
                    try {
                        result = run(req);
                    } catch (SQLException | RuntimeException e) {
                        result = failure(e);
                        synchronized (this) {
                            if (cancelRequested && e instanceof SQLException sql
                                    && Set.of("57014", "HY008", "70100").contains(
                                        Objects.toString(sql.getSQLState(), ""))) {
                                result = Map.of("cancelled", true);
                            }
                        }
                    } finally {
                        synchronized (this) {
                            activeId = null;
                            activeStatement = null;
                        }
                    }
                    try {
                        // Even a failed batch can change JDBC mode before the failing statement.
                        if (("query".equals(req[0]) || "control".equals(req[0]))
                                && result instanceof Map<?,?> fields) {
                            var response = new HashMap<Object,Object>(fields);
                            try {
                                response.put("jdbcAutoCommit", db.getAutoCommit());
                                result = response;
                            } catch (SQLException | RuntimeException unavailable) {
                                result = Map.of("connectionFailure", "Cannot verify JDBC transaction mode. Execution status unknown.");
                            }
                        }
                        reply(out, result);
                    } catch (IOException e) {
                        System.exit(1);
                    }
                });
            }
        } finally {
            worker.shutdownNow();
        }
    }

    private synchronized void cancel(String id) {
        if (!id.equals(activeId)) return;
        cancelRequested = true;
        if (activeStatement != null) {
            try {
                activeStatement.cancel();
            } catch (SQLException | RuntimeException ignored) {
                // Unsupported cancellation leaves the actual SQL result authoritative.
            }
        }
    }

    Object run(String[] a) throws SQLException {
        return switch (a[0]) {
            case "ping" -> ping();
            case "control" -> control(a[1], a[2]);
            case "catalog" -> List.of(Objects.toString(db.getCatalog(), "default"));
            case "schemas" -> schemas();
            case "tables" -> tables(a[1]);
            case "columns" -> columns(a[1], a[2]);
            case "metadata" -> metadata(a[1], a[2]);
            case "definition" -> definition(a[1], a[2], a[3]);
            case "query" -> query(a[1]);
            case "page" -> page(a);
            case "edits" -> edits(a);
            default -> throw new IllegalArgumentException();
        };
    }

    boolean ping() throws SQLException {
        try {
            return db.isValid(5);
        } catch (SQLFeatureNotSupportedException ignored) {
            return !db.isClosed();
        }
    }

    List<String> schemas() throws SQLException {
        var names = new ArrayList<String>();
        try (var rows = meta.getSchemas()) {
            while (rows.next()) names.add(rows.getString("TABLE_SCHEM"));
        } catch (SQLFeatureNotSupportedException ignored) {}
        return names;
    }

    String pattern(String s) throws SQLException {
        if (s.isEmpty()) return null;
        String esc = meta.getSearchStringEscape();
        if (esc == null || esc.isEmpty()) return s;
        return s.replace(esc, esc+esc).replace("_", esc+"_").replace("%", esc+"%");
    }

    Object tables(String schema) throws SQLException {
        var list = new ArrayList<Object>();
        try (var rows = meta.getTables(db.getCatalog(), pattern(schema), "%", null)) {
            while (rows.next()) {
                String type = rows.getString("TABLE_TYPE").toUpperCase(Locale.ROOT);
                if (!Set.of("TABLE", "BASE TABLE", "VIEW", "MATERIALIZED VIEW").contains(type)) continue;
                list.add(Map.of("schema", Objects.toString(rows.getString("TABLE_SCHEM"), ""),
                    "name", rows.getString("TABLE_NAME"), "type", type.endsWith("VIEW") ? "view" : "table"));
            }
        }
        return list;
    }

    static boolean matches(ResultSet row, String prefix, String schema, String table) throws SQLException {
        return table.equals(row.getString(prefix+"TABLE_NAME"))
                && schema.equals(Objects.toString(row.getString(prefix+"TABLE_SCHEM"), ""));
    }

    List<String> primaryKeys(String schema, String table) throws SQLException {
        var keys = new TreeMap<Integer,String>();
        try (var rows = meta.getPrimaryKeys(db.getCatalog(), schema.isEmpty() ? null : schema, table)) {
            while (rows.next()) {
                if (matches(rows, "", schema, table))
                    keys.put(rows.getInt("KEY_SEQ"), rows.getString("COLUMN_NAME"));
            }
        } catch (SQLFeatureNotSupportedException ignored) {}
        return List.copyOf(keys.values());
    }

    static String columnType(ResultSet rows) throws SQLException {
        String type = rows.getString("TYPE_NAME");
        if (type == null || type.isBlank()) return "UNKNOWN";
        int size = rows.getInt("COLUMN_SIZE");
        if (size <= 0 || type.contains("(")) return type;
        // DATA_TYPE alone also matches text, enums and vendor aliases.
        return switch (type.toUpperCase(Locale.ROOT)) {
            case "VARCHAR", "NVARCHAR", "CHAR", "NCHAR", "VARCHAR2", "NVARCHAR2",
                 "CHARACTER VARYING", "CHARACTER", "BINARY", "VARBINARY", "BINARY VARYING" ->
                size >= 1000000000 ? type : type+"("+size+")";
            case "NUMERIC", "DECIMAL", "NUMBER" -> {
                int scale = rows.getInt("DECIMAL_DIGITS");
                yield rows.wasNull() || size > 1000 ? type : type+"("+size+","+scale+")";
            }
            default -> type;
        };
    }

    Map<String,Object> columns(String schema, String table) throws SQLException {
        var keys = primaryKeys(schema, table);
        var list = new ArrayList<Object>();
        try (var rows = meta.getColumns(db.getCatalog(), pattern(schema), pattern(table), "%")) {
            while (rows.next()) {
                if (!matches(rows, "", schema, table)) continue;
                String name = rows.getString("COLUMN_NAME");
                var col = new LinkedHashMap<String,Object>();
                col.put("name", name);
                col.put("type", columnType(rows));
                col.put("nullable", rows.getInt("NULLABLE") != DatabaseMetaData.columnNoNulls);
                col.put("primaryKey", keys.contains(name));
                col.put("defaultValue", rows.getString("COLUMN_DEF"));
                col.put("comment", rows.getString("REMARKS"));
                list.add(col);
            }
        }
        return Map.of("columns", list, "primaryKeys", keys);
    }

    static String rule(int code) {
        return switch (code) {
            case DatabaseMetaData.importedKeyCascade -> "CASCADE";
            case DatabaseMetaData.importedKeyRestrict -> "RESTRICT";
            case DatabaseMetaData.importedKeySetNull -> "SET NULL";
            case DatabaseMetaData.importedKeyNoAction -> "NO ACTION";
            case DatabaseMetaData.importedKeySetDefault -> "SET DEFAULT";
            default -> null;
        };
    }

    Map<String,Object> metadata(String schema, String table) throws SQLException {
        var result = new HashMap<>(columns(schema, table));
        var indexes = new LinkedHashMap<String,Map<String,Object>>();
        var indexColumns = new HashMap<String,TreeMap<Integer,String>>();
        var incomplete = new HashSet<String>();
        var foreignKeys = new ArrayList<Object>();
        String scope = schema.isEmpty() ? null : schema;
        try (var rows = meta.getIndexInfo(db.getCatalog(), scope, table, false, true)) {
            while (rows.next()) {
                if (!matches(rows, "", schema, table)) continue;
                String name = rows.getString("INDEX_NAME");
                int type = rows.getInt("TYPE");
                if (name == null || type == DatabaseMetaData.tableIndexStatistic) continue;
                String column = rows.getString("COLUMN_NAME");
                var names = indexColumns.computeIfAbsent(name, k -> new TreeMap<>());
                if (column == null || names.put(rows.getInt("ORDINAL_POSITION"), column) != null)
                    incomplete.add(name);
                var index = indexes.computeIfAbsent(name, k -> new HashMap<>());
                index.put("name", name);
                index.put("unique", !rows.getBoolean("NON_UNIQUE"));
                index.put("indexType", switch (type) {
                    case DatabaseMetaData.tableIndexClustered -> "CLUSTERED";
                    case DatabaseMetaData.tableIndexHashed -> "HASH";
                    default -> "OTHER";
                });
                index.put("columns", names.values());
                if (rows.getString("FILTER_CONDITION") != null) incomplete.add(name);
            }
        } catch (SQLFeatureNotSupportedException ignored) {}
        try (var rows = meta.getImportedKeys(db.getCatalog(), scope, table)) {
            while (rows.next()) {
                if (!matches(rows, "FK", schema, table)) continue;
                var key = new HashMap<String,Object>();
                key.put("name", Objects.toString(rows.getString("FK_NAME"), ""));
                key.put("sequence", rows.getInt("KEY_SEQ"));
                key.put("column", rows.getString("FKCOLUMN_NAME"));
                key.put("referencedSchema", rows.getString("PKTABLE_SCHEM"));
                key.put("referencedTable", rows.getString("PKTABLE_NAME"));
                key.put("referencedColumn", rows.getString("PKCOLUMN_NAME"));
                key.put("onUpdate", rule(rows.getInt("UPDATE_RULE")));
                key.put("onDelete", rule(rows.getInt("DELETE_RULE")));
                foreignKeys.add(key);
            }
        } catch (SQLFeatureNotSupportedException ignored) {}
        result.put("indexes", indexes.values());
        result.put("incompleteIndexes", incomplete);
        result.put("foreignKeys", foreignKeys);
        result.put("specialTypeSummaries", List.of());
        return result;
    }

    Object definition(String schema, String table, String mode) throws SQLException {
        if ("mysql".equals(mode)) {
            String target = (schema.isEmpty() ? "" : quote(schema)+".") + quote(table);
            try (var st = db.createStatement(); var rows = st.executeQuery("SHOW CREATE TABLE "+target)) {
                if (rows.next()) return Map.of("native", rows.getString(2));
            }
        }
        boolean found = false;
        // Do not synthesize CREATE TABLE for views or missing objects.
        try (var rows = meta.getTables(db.getCatalog(), pattern(schema), pattern(table), null)) {
            while (rows.next()) {
                if (!matches(rows, "", schema, table)) continue;
                String kind = rows.getString("TABLE_TYPE").toUpperCase(Locale.ROOT);
                if (!kind.equals("TABLE") && !kind.equals("BASE TABLE")) return Map.of("kind", kind);
                found = true;
                break;
            }
        }
        if (!found) return Map.of();
        var result = metadata(schema, table);
        result.put("quote", meta.getIdentifierQuoteString().trim());
        return result;
    }

    String quote(String id) throws SQLException {
        String q = meta.getIdentifierQuoteString().trim();
        if (q.isEmpty()) {
            if (!id.matches("[a-zA-Z_][a-zA-Z0-9_]*")) throw new IllegalArgumentException();
            return id;
        }
        String end = q.equals("[") ? "]" : q;
        return q + id.replace(end, end+end) + end;
    }

    // Auto-commit uses an isolated writer. Manual edits share the editor transaction.
    boolean edits(String[] a) throws SQLException {
        if (db.isReadOnly()) throw new SQLException("Read-only connection", "25000");
        if (!db.getAutoCommit()) {
            // Fail before the first write if the driver has no savepoints.
            Savepoint batch = db.setSavepoint();
            try {
                applyEdits(a);
            } catch (SQLException | RuntimeException failure) {
                try {
                    db.rollback(batch);
                } catch (SQLException rollbackFailure) {
                    // The batch may be incomplete. Never permit a subsequent commit.
                    throw new SQLNonTransientConnectionException("Rollback failed", "08007", rollbackFailure);
                }
                throw failure;
            } finally {
                // SQL Server supports rollback to a savepoint but not release.
                try { db.releaseSavepoint(batch); } catch (SQLException ignored) {}
            }
            return true;
        }
        try (var writer = DriverManager.getConnection(writeUrl, writeProperties)) {
            if (!Objects.equals(db.getCatalog(), writer.getCatalog())
                    || !writer.getMetaData().supportsTransactions()) throw new SQLException("Catalog or transaction mismatch", "25000");
            var agent = new DbPawJdbc(writer);
            writer.setAutoCommit(false);
            try {
                agent.applyEdits(a);
                writer.commit();
                return true;
            } catch (SQLException | RuntimeException e) {
                writer.rollback();
                throw e;
            }
        }
    }

    void applyEdits(String[] a) throws SQLException {
        String schema = a[1], table = a[2], catalog = db.getCatalog();
        String scope = schema.isEmpty() ? null : schema;
        String target = (schema.isEmpty() ? "" : quote(schema)+".") + quote(table);
        var keys = new LinkedHashSet<String>();
        var types = new HashMap<String,Integer>();
        try (var rs = meta.getPrimaryKeys(catalog, scope, table)) {
            while (rs.next()) {
                if (table.equals(rs.getString("TABLE_NAME"))
                        && schema.equals(Objects.toString(rs.getString("TABLE_SCHEM"), "")))
                    keys.add(rs.getString("COLUMN_NAME"));
            }
        }
        if (keys.isEmpty()) throw new SQLException("Missing primary key", "42000");
        try (var rs = meta.getColumns(catalog, pattern(schema), pattern(table), "%")) {
            while (rs.next()) {
                if (table.equals(rs.getString("TABLE_NAME"))
                        && schema.equals(Objects.toString(rs.getString("TABLE_SCHEM"), "")))
                    types.put(rs.getString("COLUMN_NAME"), rs.getInt("DATA_TYPE"));
            }
        }
        int index = 3;
        while (index < a.length) {
            String op = a[index++];
            var original = new LinkedHashMap<String,String>();
            var values = new LinkedHashMap<String,String>();
            for (int n = Integer.parseInt(a[index++]); n > 0; n--)
                original.put(a[index++], a[index++]);
            for (int n = Integer.parseInt(a[index++]); n > 0; n--) {
                String col = a[index++];
                boolean isNull = Boolean.parseBoolean(a[index++]);
                String value = a[index++];
                values.put(col, isNull ? null : value);
            }
            if (!op.equals("insert") && !original.keySet().equals(keys))
                throw new SQLException("Incomplete primary key", "42000");
            var columns = new StringJoiner(", ");
            var assignments = new StringJoiner(", ");
            var where = new StringJoiner(" AND ");
            for (String col : values.keySet()) {
                columns.add(quote(col));
                assignments.add(quote(col)+" = ?");
            }
            for (String key : original.keySet()) where.add(quote(key)+" = ?");
            String sql = switch (op) {
                case "insert" -> "INSERT INTO "+target+" ("+columns+") VALUES ("
                    +String.join(", ", Collections.nCopies(values.size(), "?"))+")";
                case "update" -> "UPDATE "+target+" SET "+assignments+" WHERE "+where;
                case "delete" -> "DELETE FROM "+target+" WHERE "+where;
                default -> throw new IllegalArgumentException();
            };
            try (var st = db.prepareStatement(sql)) {
                int i = 1;
                for (var fields : List.of(values, original)) {
                    for (var entry : fields.entrySet()) {
                        Integer type = types.get(entry.getKey());
                        if (type == null) throw new SQLException("Unknown column", "42S22");
                        String value = entry.getValue();
                        if (value == null) st.setNull(i, type);
                        else if (type == Types.BINARY || type == Types.VARBINARY || type == Types.LONGVARBINARY || type == Types.BLOB)
                            st.setBytes(i, Base64.getDecoder().decode(value));
                        else st.setObject(i, value, type);
                        i++;
                    }
                }
                if (st.executeUpdate() != 1) throw new SQLException("Stale row", "40001");
            }
        }
    }

    String resolveColumn(Map<String,Integer> columns, String name) throws SQLException {
        if (columns.containsKey(name)) return name;
        String found = null;
        for (String col : columns.keySet()) {
            if (!col.equalsIgnoreCase(name)) continue;
            if (found != null) throw new SQLException("Ambiguous column", "42702");
            found = col;
        }
        if (found == null) throw new SQLException("Unknown column", "42S22");
        return found;
    }

    PreparedStatement preparePage(String sql, List<String> values, List<Integer> types) throws SQLException {
        var statement = db.prepareStatement(sql);
        try {
            for (int i = 0; i < values.size(); i++) {
                statement.setObject(i+1, values.get(i), types.get(i));
            }
            return statement;
        } catch (SQLException | RuntimeException e) {
            statement.close();
            throw e;
        }
    }

    Object page(String[] a) throws SQLException {
        long start = System.nanoTime();
        String table = (a[1].isEmpty() ? "" : quote(a[1])+".") + quote(a[2]);
        long offset = Long.parseLong(a[3]);
        int limit = Integer.parseInt(a[4]);
        String clause = a[6];
        int minimumVersion = Integer.parseInt(a[7]);
        boolean requiresOrder = Boolean.parseBoolean(a[8]);
        var columns = new LinkedHashMap<String,Integer>();
        if (a.length > 9) {
            try (var st = db.createStatement(); var rs = st.executeQuery("SELECT * FROM "+table+" WHERE 1=0")) {
                var m = rs.getMetaData();
                for (int i = 1; i <= m.getColumnCount(); i++)
                    columns.put(m.getColumnLabel(i), m.getColumnType(i));
            }
        }
        var filter = new StringBuilder();
        var values = new ArrayList<String>();
        var types = new ArrayList<Integer>();
        var order = new LinkedHashMap<String,String>();
        int type = Types.VARCHAR;
        // Only the Rust grid compiler emits "sql" fragments (fixed operators).
        // Column names and parameter values always travel in distinct fields.
        for (int i = 9; i < a.length; i += 2) {
            String text = a[i+1];
            switch (a[i]) {
                case "sql" -> filter.append(text);
                case "column" -> {
                    String column = resolveColumn(columns, text);
                    type = columns.get(column);
                    filter.append(quote(column));
                }
                case "value" -> {
                    filter.append('?');
                    values.add(text);
                    types.add(type);
                }
                case "asc", "desc" -> {
                    String name = resolveColumn(columns, text);
                    if (order.put(name, a[i].equals("desc") ? " DESC" : " ASC") != null)
                        throw new SQLException("Duplicate sort key", "42000");
                }
                default -> throw new IllegalArgumentException();
            }
        }
        if (!clause.isEmpty()) {
            for (String key : primaryKeys(a[1], a[2])) order.putIfAbsent(key, " ASC");
        }
        if ((requiresOrder && order.isEmpty())
                || (minimumVersion > 0 && meta.getDatabaseMajorVersion() < minimumVersion))
            clause = "";
        String from = " FROM " + table + (filter.isEmpty() ? "" : " WHERE " + filter);
        var ordering = new StringJoiner(", ", " ORDER BY ", "").setEmptyValue("");
        for (var entry : order.entrySet()) ordering.add(quote(entry.getKey()) + entry.getValue());
        String sql = "SELECT *" + from + ordering + (clause.isEmpty() ? "" : " " + clause);
        Map<String,Object> result;
        try (var st = preparePage(sql, values, types); var rs = st.executeQuery()) {
            result = rows(rs, clause.isEmpty() ? offset : 0, limit, true);
        }
        if (Boolean.parseBoolean(a[5])) {
            try (var st = preparePage("SELECT COUNT(*)"+from, values, types); var rs = st.executeQuery()) {
                if (rs.next()) result.put("total", rs.getLong(1));
            }
        }
        result.put("timeTakenMs", (System.nanoTime()-start)/1000000);
        return result;
    }

    Object cell(ResultSet rs, int i, int type) throws SQLException {
        // Preserve BIGINT, DECIMAL and temporal values as text.
        return switch (type) {
            case Types.BINARY, Types.VARBINARY, Types.LONGVARBINARY, Types.BLOB -> {
                byte[] bytes = rs.getBytes(i);
                yield bytes == null ? null : Base64.getEncoder().encodeToString(bytes);
            }
            case Types.BOOLEAN -> rs.getObject(i) == null ? null : rs.getBoolean(i);
            case Types.INTEGER, Types.SMALLINT, Types.TINYINT -> {
                long n = rs.getLong(i);
                yield rs.wasNull() ? null : n;
            }
            default -> rs.getString(i);
        };
    }

    Map<String,Object> rows(ResultSet rs, long offset, int limit, boolean page) throws SQLException {
        var result = new HashMap<String,Object>();
        var data = new ArrayList<Object>();
        var cols = new ArrayList<Object>();
        result.put("columns", cols);
        result.put("data", data);
        result.put("success", true);
        var m = rs.getMetaData();
        var labels = new ArrayList<String>();
        for (int i=1; i<=m.getColumnCount(); i++) {
            String name = m.getColumnLabel(i);
            String label = name;
            for (int n=2; labels.contains(label); n++) label = name + "_" + n;
            labels.add(label);
            cols.add(Map.of("name", label, "type", m.getColumnTypeName(i)));
        }
        while (offset > 0 && rs.next()) offset--;
        while (offset == 0 && data.size() < limit && rs.next()) {
            var row = new LinkedHashMap<String,Object>();
            for (int i=1; i<=labels.size(); i++) row.put(labels.get(i-1), cell(rs, i, m.getColumnType(i)));
            data.add(row);
        }
        if (!page && data.size() == limit && rs.next()) return Map.of("failure", "More than 10000 rows. Limit the query.");
        result.put("rowCount", data.size());
        return result;
    }

    Map<String,Object> query(String sql) throws SQLException {
        Map<String,Object> result;
        long start = System.nanoTime();
        try (var st = db.createStatement()) {
            synchronized (this) {
                if (cancelRequested) return Map.of("cancelled", true);
                activeStatement = st;
            }
            if (querySeconds > 0) st.setQueryTimeout(querySeconds);
            if (!st.execute(sql)) {
                result = new HashMap<>();
                result.put("columns", List.of());
                result.put("data", List.of());
                result.put("success", true);
                result.put("rowCount", Math.max(0, st.getUpdateCount()));
            } else try (var rs = st.getResultSet()) {
                result = rows(rs, 0, 10000, false);
                if (result.containsKey("failure")) return result;
            }
        }
        result.put("timeTakenMs", (System.nanoTime()-start)/1000000);
        return result;
    }
}
