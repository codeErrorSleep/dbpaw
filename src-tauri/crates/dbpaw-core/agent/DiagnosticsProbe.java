import java.net.SocketTimeoutException;
import java.net.UnknownHostException;
import java.security.cert.CertificateException;
import java.sql.SQLException;
import javax.net.ssl.SSLHandshakeException;

// Run by scripts/test-integration.sh in a temporary directory, never bundled.
class DiagnosticsProbe {
    static void check(String expected, Throwable error) {
        var result = DbPawJdbc.openingFailure(error);
        if (!expected.equals(result.get("openingFailure")) || result.toString().contains("secret")) {
            throw new AssertionError(result);
        }
    }

    public static void main(String[] args) {
        check("dns", new SQLException("secret", "08001", new UnknownHostException("secret")));
        check("network", new SQLException("secret", "08S01"));
        check("timeout", new SQLException("secret", "08001", new SocketTimeoutException("secret")));
        check("auth", new SQLException("secret", "28P01"));
        check("certificate", new SQLException("secret", "08S01",
            new SSLHandshakeException("secret").initCause(new CertificateException("secret"))));
        check("tls", new SSLHandshakeException("secret"));
        check("driver", new NoClassDefFoundError("secret"));
        check("java", new UnsupportedClassVersionError("secret"));
        check("unknown", new SQLException("secret", "bad-secret"));
    }
}
