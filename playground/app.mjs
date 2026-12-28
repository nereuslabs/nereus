import { cases, runExercise } from './runner.mjs';

const form = document.querySelector('#exercise');
const select = document.querySelector('#case');
const expression = document.querySelector('#expression');
const runButton = document.querySelector('#run');
const output = document.querySelector('#output');
const status = document.querySelector('#run-status');
const reflection = document.querySelector('#reflection');
let pending;

function resetRun() {
  pending?.abort();
  pending = undefined;
  runButton.disabled = false;
  output.textContent = 'No exercise run yet.';
  status.textContent = '';
  reflection.hidden = true;
}

form.addEventListener('change', (event) => {
  resetRun();
  if (event.target === select) {
    for (const radio of form.elements.prediction) radio.checked = false;
    const { left, right } = cases[select.value];
    expression.textContent = `${left}_u8.checked_add(${right})`;
  }
});

form.addEventListener('submit', async (event) => {
  event.preventDefault();
  resetRun();
  const contents = new FormData(form);
  const prediction = contents.get('prediction');
  const current = new AbortController();
  pending = current;
  runButton.disabled = true;
  status.textContent = 'Running the WebAssembly exercise…';

  try {
    const result = await runExercise(contents.get('case'), { signal: current.signal });
    if (pending !== current) return;
    output.textContent = result;
    status.textContent = result.startsWith(prediction)
      ? 'Your prediction matches the guest output.'
      : 'The guest returned a different result from your prediction.';
    reflection.hidden = false;
  } catch {
    if (pending !== current) return;
    status.textContent = 'The exercise could not run. Check that the WebAssembly asset was built and is being served, then try again.';
  } finally {
    if (pending === current) {
      pending = undefined;
      runButton.disabled = false;
    }
  }
});
