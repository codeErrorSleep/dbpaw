export const jdbcPresets = [
  {
    name: "H2",
    driver: "org.h2.Driver",
    url: "jdbc:h2:mem:dbpaw",
    coordinate: "com.h2database:h2:2.3.232",
  },
  {
    name: "PostgreSQL",
    driver: "org.postgresql.Driver",
    url: "jdbc:postgresql://localhost:5432/postgres",
    coordinate: "org.postgresql:postgresql:42.7.8",
  },
  {
    name: "MySQL",
    driver: "com.mysql.cj.jdbc.Driver",
    url: "jdbc:mysql://localhost:3306/example",
    coordinate: "com.mysql:mysql-connector-j:9.5.0",
  },
  {
    name: "MariaDB",
    driver: "org.mariadb.jdbc.Driver",
    url: "jdbc:mariadb://localhost:3306/example",
    coordinate: "org.mariadb.jdbc:mariadb-java-client:3.5.6",
  },
  {
    name: "Oracle",
    driver: "oracle.jdbc.OracleDriver",
    url: "jdbc:oracle:thin:@//localhost:1521/FREEPDB1",
    coordinate: "com.oracle.database.jdbc:ojdbc11:23.8.0.25.04",
  },
  {
    name: "SQL Server",
    driver: "com.microsoft.sqlserver.jdbc.SQLServerDriver",
    url: "jdbc:sqlserver://localhost:1433;databaseName=example;encrypt=true",
    coordinate: "com.microsoft.sqlserver:mssql-jdbc:12.10.1.jre11",
  },
  {
    name: "IBM Db2",
    driver: "com.ibm.db2.jcc.DB2Driver",
    url: "jdbc:db2://localhost:50000/SAMPLE",
    coordinate: "com.ibm.db2:jcc:11.5.9.0",
  },
  { name: "custom", driver: "", url: "jdbc:", coordinate: "" },
];
