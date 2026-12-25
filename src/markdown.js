// Emit text tokens only. Model output never becomes HTML, a URL, or an image.
export function inline(text) {
  return text
    .split(/(\x60[^\x60\n]+\x60|\*\*[^*\n]+\*\*|\*[^*\n]+\*)/g)
    .filter(Boolean)
    .map((part) => {
      if (part.length > 2 && part.startsWith("`") && part.endsWith("`"))
        return { tag: "code", text: part.slice(1, -1) };
      if (part.length > 4 && part.startsWith("**") && part.endsWith("**"))
        return { tag: "strong", text: part.slice(2, -2) };
      if (part.length > 2 && part.startsWith("*") && part.endsWith("*"))
        return { tag: "em", text: part.slice(1, -1) };
      return { tag: "span", text: part };
    });
}

export function blocks(text) {
  const lines = text.replace(/\r\n?/g, "\n").split("\n");
  const list = /^\s*(?:([-*+])|\d+[.)])\s+(.+)/;
  const cells = (line) =>
    line
      .trim()
      .replace(/^\||\|$/g, "")
      .split("|")
      .map((cell) => cell.trim());
  const result = [];
  for (let i = 0; i < lines.length; i++) {
    const line = lines[i];
    if (!line.trim()) continue;
    const fence = line.match(/^\s*(```|~~~)(.*)/);
    const heading = line.match(/^\s*(#{1,6})\s+(.+)/);
    const item = line.match(list);
    if (fence) {
      const code = [];
      while (++i < lines.length && lines[i].trim() !== fence[1])
        code.push(lines[i]);
      result.push({ tag: "pre", lang: fence[2].trim(), text: code.join("\n") });
    } else if (
      line.includes("|") &&
      lines[i + 1]?.includes("|") &&
      cells(lines[i + 1]).every((c) => /^:?-+:?$/.test(c))
    ) {
      const rows = [cells(line)];
      i++;
      while (lines[i + 1]?.includes("|")) rows.push(cells(lines[++i]));
      result.push({ tag: "table", rows });
    } else if (heading) {
      result.push({
        tag: "h" + Math.min(heading[1].length + 2, 6),
        text: heading[2],
      });
    } else if (item) {
      const items = [item[2]];
      while (i + 1 < lines.length) {
        const next = lines[i + 1].match(list);
        if (!next || !!next[1] !== !!item[1]) break;
        items.push(next[2]);
        i++;
      }
      result.push({ tag: item[1] ? "ul" : "ol", items });
    } else if (/^\s*>/.test(line))
      result.push({ tag: "blockquote", text: line.replace(/^\s*>\s?/, "") });
    else if (/^\s*---+\s*$/.test(line)) result.push({ tag: "hr", text: "" });
    else result.push({ tag: "p", text: line });
  }
  return result;
}
