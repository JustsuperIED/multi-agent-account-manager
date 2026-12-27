export function cleanDraft(text: string, format: string): string {
  const lines = text.split(/\r?\n/).map(line => line.trim());
  return format === "保留换行" ? lines.join("\n") : lines.filter(Boolean).join(" ");
}
