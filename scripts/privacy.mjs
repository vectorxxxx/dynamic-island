import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync, lstatSync } from "node:fs";
import { join, resolve, relative, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const git = (...args) => execFileSync("git", args, {encoding:"utf8", maxBuffer:64 * 1024 * 1024});
const anonymous = /^[^@\s]+@users\.noreply\.github\.com$/i;
const rules = [
  ["user directory", /(?:[a-z]:[\\/]+users[\\/]+|\/(?:home|Users)\/)(?!(?:example|demo|public|runneradmin|runner)(?:[\\/"'\s]|$))[\p{L}\d_.-]+/iu],
  ["private workspace", /[a-z]:[\\/]+workspace-[a-z0-9]+/i],
  ["private network", /https?:\/\/(?:10\.\d+|192\.168|172\.(?:1[6-9]|2\d|3[01]))\.\d+\.\d+/im],
  ["private skill", /\b\d{2}-[a-z][a-z0-9]+-[a-z][\w-]+/],
  ["secret", /(?:-----BEGIN (?:[A-Z]+ )?PRIVATE KEY-----|github_pat_[a-z0-9_]{35,}|gh[pousr]_[a-z0-9]{30,}|sk-[a-z0-9_-]{35,})/i],
  ["email", /[a-z0-9._%+-]{1,64}@(?![23]x\.png|users\.noreply\.github\.com\b|example\.(?:com|org|net)\b)[a-z0-9.-]{1,128}\.[a-z]{2,24}\b/i],
];

export function inspect(data, terms = []) {
  const texts = [data.toString("utf8")];
  if (data.includes(0)) texts.push(data.toString("utf16le"), data.subarray(1).toString("utf16le"));
  const results = new Set();
  for (const text of texts) {
    // Bundled OpenSSL assembly attribution, retained verbatim in upstream binaries.
    const s = text.replaceAll("appro" + "@openssl.org", "");
    for (const [name, pattern] of rules) if (pattern.test(s)) results.add(name);
    const lower = s.toLowerCase();
    if (terms.some(t => lower.includes(t.toLowerCase()))) results.add("private keyword");
  }
  return [...results];
}

// Scan historical blobs as well as the checkout. Deleting a file does not remove its history.
function scanHistory(terms, report) {
  const objects = git("rev-list","--objects","--all").trim().split("\n");
  const ids = objects.map(line => line.split(" ", 1)[0]);
  for (let i = 0; i < ids.length; i += 64) {
    const batch = ids.slice(i, i+64);
    const bytes = execFileSync("git", ["cat-file", "--batch"], {
      input: batch.join("\n")+"\n", maxBuffer: 128 * 1024 * 1024,
    });
    let offset = 0;
    for (const id of batch) {
      const end = bytes.indexOf(10,offset);
      const [hash, type, size] = bytes.toString("ascii",offset,end).split(" ");
      if (hash !== id || !/^\d+$/.test(size)) throw Error("Invalid Git object");
      const data = bytes.subarray(end+1,end+1+Number(size));
      offset = end+2+Number(size);
      if (type === "tree") continue;
      for (const rule of inspect(data,terms)) report("Git "+type+" "+id.slice(0,10),rule);
    }
  }
  for (const rule of inspect(Buffer.from(objects.join("\n")),terms)) report("Git paths",rule);
}

function main(args) {
  const local = git("rev-parse","--git-path","privacy-patterns.txt").trim();
  const terms = [existsSync(local) ? readFileSync(local,"utf8") : "", process.env.PRIVACY_PATTERNS || ""]
    .join("\n").split(/\r?\n/).map(t => t.trim()).filter(Boolean);
  let failed = false, checked = 0;
  function report(file, rule) {
    console.error("Privacy check failed", file, rule);
    failed = true;
  }
  function scan(file, root = ".") {
    const label = relative(root, file);
    const stat = lstatSync(file);
    if (stat.isSymbolicLink()) return report(label,"symbolic link");
    if (stat.isDirectory()) {
      for (const item of readdirSync(file)) scan(join(file,item),root);
      return;
    }
    if (/(?:^|[\\/])(?:workflows\.json|\.env(?:\..*)?|[^\\/]+\.(?:key|pfx|p12|pem))$/i.test(file))
      report(label,"private file");
    checked++;
    for (const rule of inspect(Buffer.concat([Buffer.from(label+"\n"),readFileSync(file)]),terms)) report(label,rule);
  }
  if (args.length) {
    for (const path of args) scan(path,dirname(path));
  } else {
    for (const path of git("ls-files","-z").split("\0").filter(Boolean)) scan(path);
    const ids = git("log","--all","--format=%ae%n%ce").trim().split(/\r?\n/);
    ids.push(...git("for-each-ref","refs/tags","--format=%(taggeremail:trim)").split(/\r?\n/).filter(Boolean));
    if (!process.env.GITHUB_ACTIONS) {
      for (const key of ["GIT_AUTHOR_IDENT","GIT_COMMITTER_IDENT"])
        ids.push(git("var",key).match(/<([^<>]+)>/)?.[1] ?? "");
    }
    if (ids.some(id => !anonymous.test(id))) report("Git","author, committer or tagger email");
    scanHistory(terms,report);
  }
  if (!checked) report("input","empty scan");
  if (failed) process.exitCode = 1;
  else console.log("Privacy check passed",checked,"files");
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) main(process.argv.slice(2));
