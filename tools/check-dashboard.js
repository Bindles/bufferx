// Check that the inline script in the panel dashboard parses.
const html = await Bun.file("src/dashboard.html").text();
const m = html.match(/<script>([\s\S]*?)<\/script>/);
if (!m) {
  console.error("dashboard_js_syntax_fail: no inline script");
  process.exit(1);
}
new Function(m[1]);
console.log("dashboard_js_syntax_ok", m[1].length);
