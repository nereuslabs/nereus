import { cases, runExercise } from './runner.mjs';

const form = document.querySelector('#exercise');
const select = document.querySelector('#case');
const expression = document.querySelector('#expression');
const runButton = document.querySelector('#run');
const output = document.querySelector('#output');
const status = document.querySelector('#run-status');
const reflection = document.querySelector('#reflection');
const reflectionPrompt = document.querySelector('#reflection-prompt');
const nextButton = document.querySelector('#next-case');
const progress = document.querySelector('#practice-progress');
const comparison = document.querySelector('#comparison');
const caseIds = Array.from(select.options, (option) => option.value);
const completedCases = new Set();
const prompts = {
  inRange: 'Why does Rust return Some(42) even though it could return 42 directly?',
  atLimit: '255 is the largest u8 value. Why does reaching it still return Some?',
  overflow: 'How does None help a caller detect overflow that would otherwise wrap to zero?',
};
let pending;

function resetRun() {
  pending?.abort();
  pending = undefined;
  runButton.removeAttribute('aria-disabled');
  output.textContent = 'No exercise run yet.';
  output.hidden = false;
  status.textContent = '';
  reflection.hidden = true;
}

function updateCase() {
  resetRun();
  for (const radio of form.elements.prediction) radio.checked = false;
  const { left, right } = cases[select.value];
  expression.textContent = `${left}_u8.checked_add(${right})`;
}

form.addEventListener('change', (event) => {
  if (event.target === select) updateCase();
  else resetRun();
});

nextButton.addEventListener('click', () => {
  const nextCase = caseIds.find((caseId) => !completedCases.has(caseId));
  if (!nextCase) return;
  select.value = nextCase;
  updateCase();
  select.focus();
});

form.addEventListener('submit', async (event) => {
  event.preventDefault();
  if (pending) return;
  resetRun();
  const contents = new FormData(form);
  const caseId = contents.get('case');
  const prediction = contents.get('prediction');
  const current = new AbortController();
  pending = current;
  runButton.setAttribute('aria-disabled', 'true');
  output.hidden = true;
  status.textContent = 'Running the WebAssembly exercise…';

  try {
    const result = await runExercise(caseId, { signal: current.signal });
    if (pending !== current) return;
    if (!result.trim()) throw new Error('The WebAssembly exercise returned no output.');

    output.textContent = result;
    output.hidden = false;
    status.textContent = result.startsWith(prediction)
      ? 'Your prediction matches the guest output.'
      : 'The guest returned a different result from your prediction.';
    if (!completedCases.has(caseId)) {
      completedCases.add(caseId);
      progress.textContent = `${completedCases.size} of ${caseIds.length} cases completed`;
    }
    const practiceComplete = completedCases.size === caseIds.length;
    comparison.hidden = !practiceComplete;
    nextButton.hidden = practiceComplete;
    reflectionPrompt.textContent = prompts[caseId];
    reflection.hidden = false;
  } catch {
    if (pending !== current) return;
    status.textContent = 'The exercise could not run. Check that the WebAssembly asset was built and is being served, then try again.';
  } finally {
    if (pending === current) {
      pending = undefined;
      runButton.removeAttribute('aria-disabled');
    }
  }
});
