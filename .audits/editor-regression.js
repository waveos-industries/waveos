async () => {
  const snapshot = await (await fetch('/api/snapshot')).json();
  if (!snapshot.project.path.startsWith('/private/tmp/waveos-editor-review-')) throw new Error('Use only the temporary editor review project');
  const root = () => document.querySelector('.app-window:not([hidden])');
  const button = text => [...root().querySelectorAll('button')].find(item => item.textContent.trim() === text);
  const waitFor = predicate => new Promise((resolve, reject) => {
    const observer = new MutationObserver(check);
    const timeout = setTimeout(() => { observer.disconnect(); reject(new Error('Editor condition timed out')); }, 5000);
    function check() {
      if (predicate()) { observer.disconnect(); clearTimeout(timeout); resolve(); }
    }
    observer.observe(document.body, { childList: true, subtree: true, attributes: true, characterData: true });
    check();
  });
  const read = async () => {
    const response = await fetch('/api/file?path=fixture.txt');
    if (!response.ok) throw new Error('Cannot read fixture');
    return (await response.json()).content;
  };
  const setText = text => {
    const editor = root().querySelector('textarea');
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value').set.call(editor, text);
    editor.dispatchEvent(new Event('input', { bubbles: true }));
  };
  if (await read() !== 'original content\n') throw new Error('Expected a fresh temporary fixture');
  await waitFor(() => button('Editar'));
  button('Editar').click();
  await waitFor(() => root().querySelector('textarea'));
  setText('saved content\n');
  await waitFor(() => root().querySelector('textarea')?.textContent === 'saved content\n');
  button('Salvar arquivo').click();
  await waitFor(() => button('Editar'));
  if (await read() !== 'saved content\n') throw new Error('Initial save failed');
  button('Editar').click();
  await waitFor(() => root().querySelector('textarea'));
  setText('discarded content\n');
  await waitFor(() => root().querySelector('textarea')?.textContent === 'discarded content\n');
  button('Descartar').click();
  await waitFor(() => button('Editar'));
  button('Editar').click();
  await waitFor(() => root().querySelector('textarea'));
  const displayed = root().querySelector('textarea').value;
  button('Salvar arquivo').click();
  await waitFor(() => button('Editar'));
  const persisted = await read();
  return { displayed, persisted, passed: displayed === persisted && persisted === 'saved content\n' };
}
