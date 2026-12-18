export const INSTRUCTIONS_LIMIT_BYTES = 16_384;

export function instructionsByteLength(text: string): number {
  return new TextEncoder().encode(text).length;
}

export function slugifyAgentName(name: string): string {
  return name
    .normalize('NFD')
    .replace(/[̀-ͯ]/g, '')
    .toLowerCase()
    .replace(/[^a-z0-9_-]+/g, '-')
    .replace(/-+/g, '-')
    .replace(/^-+|-+$/g, '');
}

export async function readInstructionsFile(
  file: File
): Promise<{ text: string; suggestedName: string }> {
  const bytes = await file.arrayBuffer();
  let text: string;
  try {
    text = new TextDecoder('utf-8', { fatal: true }).decode(bytes);
  } catch {
    throw new Error('O arquivo não é um texto UTF-8.');
  }
  if (!text.trim()) {
    throw new Error('O arquivo está vazio.');
  }
  const size = instructionsByteLength(text);
  if (size > INSTRUCTIONS_LIMIT_BYTES) {
    throw new Error(
      `Arquivo muito grande: ${size} bytes (limite de ${INSTRUCTIONS_LIMIT_BYTES} bytes).`
    );
  }
  return { text, suggestedName: file.name.replace(/\.(md|markdown)$/i, '') };
}
