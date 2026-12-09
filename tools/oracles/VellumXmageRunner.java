package org.mage.test.vellum;

import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.nio.file.Paths;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import org.junit.runner.Description;
import org.junit.runner.JUnitCore;
import org.junit.runner.notification.Failure;
import org.junit.runner.notification.RunListener;

/**
 * Runs exported Vellum XMage JUnit 4 test classes directly without Maven or Surefire and writes
 * a JSON object mapping {@code "<SimpleClassName>.<methodName>"} to {@code null} (pass) or the
 * first line of the failure message (capped at 300 characters).
 */
public final class VellumXmageRunner {
    private static final int MESSAGE_LIMIT = 300;

    private VellumXmageRunner() {}

    public static void main(String[] args) throws Exception {
        if (args.length != 2) {
            System.err.println("usage: VellumXmageRunner <results.json> <classes.txt>");
            System.exit(2);
        }
        Path resultsPath = Paths.get(args[0]);
        List<String> names = Files.readAllLines(Paths.get(args[1]), StandardCharsets.UTF_8);
        List<Class<?>> classes = new ArrayList<>();
        for (String raw : names) {
            String name = raw.trim();
            if (!name.isEmpty()) {
                classes.add(Class.forName(name));
            }
        }

        final Map<String, String> outcomes = new LinkedHashMap<>();
        JUnitCore core = new JUnitCore();
        core.addListener(
            new RunListener() {
                @Override
                public void testStarted(Description description) {
                    String key = testKey(description);
                    if (key != null) {
                        outcomes.put(key, null);
                    }
                }

                @Override
                public void testFailure(Failure failure) {
                    recordFailure(failure.getDescription(), failure);
                }

                @Override
                public void testAssumptionFailure(Failure failure) {
                    recordFailure(failure.getDescription(), failure);
                }

                @Override
                public void testIgnored(Description description) {
                    String key = testKey(description);
                    if (key != null) {
                        outcomes.put(key, "skipped");
                    }
                }

                private void recordFailure(Description description, Failure failure) {
                    String key = testKey(description);
                    if (key == null) {
                        return;
                    }
                    if (outcomes.get(key) != null) {
                        return;
                    }
                    String text = failure.getMessage();
                    if (text != null) {
                        text = text.trim();
                    }
                    String message;
                    if (text != null && !text.isEmpty()) {
                        int nl = text.indexOf('\n');
                        String first = nl >= 0 ? text.substring(0, nl).trim() : text;
                        if (first.endsWith("\r")) {
                            first = first.substring(0, first.length() - 1);
                        }
                        message =
                            first.length() > MESSAGE_LIMIT
                                ? first.substring(0, MESSAGE_LIMIT)
                                : first;
                    } else if (failure.getException() != null) {
                        message = failure.getException().getClass().getSimpleName();
                    } else {
                        message = "failure";
                    }
                    outcomes.put(key, message);
                }
            }
        );

        core.run(classes.toArray(new Class<?>[0]));
        writeJson(resultsPath, outcomes);
    }

    private static String testKey(Description description) {
        String method = description.getMethodName();
        Class<?> testClass = description.getTestClass();
        if (method == null || testClass == null) {
            return null;
        }
        return testClass.getSimpleName() + "." + method;
    }

    private static void writeJson(Path path, Map<String, String> outcomes) throws IOException {
        StringBuilder sb = new StringBuilder();
        sb.append("{\n");
        int i = 0;
        for (Map.Entry<String, String> entry : outcomes.entrySet()) {
            if (i++ > 0) {
                sb.append(",\n");
            }
            sb.append("  ");
            appendJsonString(sb, entry.getKey());
            sb.append(": ");
            if (entry.getValue() == null) {
                sb.append("null");
            } else {
                appendJsonString(sb, entry.getValue());
            }
        }
        sb.append("\n}\n");
        Files.write(path, sb.toString().getBytes(StandardCharsets.UTF_8));
    }

    private static void appendJsonString(StringBuilder sb, String value) {
        sb.append('"');
        for (int i = 0; i < value.length(); i++) {
            char c = value.charAt(i);
            switch (c) {
                case '"':
                    sb.append("\\\"");
                    break;
                case '\\':
                    sb.append("\\\\");
                    break;
                case '\b':
                    sb.append("\\b");
                    break;
                case '\f':
                    sb.append("\\f");
                    break;
                case '\n':
                    sb.append("\\n");
                    break;
                case '\r':
                    sb.append("\\r");
                    break;
                case '\t':
                    sb.append("\\t");
                    break;
                default:
                    if (c < 0x20) {
                        sb.append(String.format("\\u%04x", (int) c));
                    } else {
                        sb.append(c);
                    }
            }
        }
        sb.append('"');
    }
}
