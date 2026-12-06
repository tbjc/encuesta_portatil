import { answerText, assignmentStatusLabel, formatDuration, isSurveyFinished, percentage } from './format';
import type { AnswerResult, QuestionResult } from './models';

function question(overrides: Partial<QuestionResult> = {}): QuestionResult {
  return {
    id: 1,
    position: 1,
    kind: 'single_choice',
    prompt: '¿Sí o no?',
    help_text: null,
    is_required: true,
    answered: 2,
    options: [
      { id: 10, position: 1, label: 'Sí', count: 1 },
      { id: 11, position: 2, label: 'No', count: 1 },
    ],
    ...overrides,
  };
}

function answer(overrides: Partial<AnswerResult> = {}): AnswerResult {
  return {
    question_id: 1,
    value_text: null,
    option_ids: [],
    saved_at: '2026-01-01T00:00:00.000Z',
    ...overrides,
  };
}

describe('answerText', () => {
  it('joins the selected option labels', () => {
    const text = answerText(question(), answer({ option_ids: [10, 11] }));
    expect(text).toBe('Sí; No');
  });

  it('falls back when nothing was selected or saved', () => {
    expect(answerText(question(), answer())).toBe('Sin respuesta');
    expect(answerText(question(), undefined)).toBe('Sin respuesta');
  });

  it('trims text answers and ignores options for text questions', () => {
    const textQuestion = question({ kind: 'long_text', options: [] });
    const textAnswer = answer({ value_text: '  hola  ', option_ids: [10] });
    expect(answerText(textQuestion, textAnswer)).toBe('hola');
    expect(
      answerText(question({ kind: 'short_text', options: [] }), answer({ value_text: '   ' })),
    ).toBe('Sin respuesta');
  });
});

describe('percentage', () => {
  it('rounds and avoids division by zero', () => {
    expect(percentage(1, 3)).toBe(33);
    expect(percentage(2, 3)).toBe(67);
    expect(percentage(0, 0)).toBe(0);
  });
});

describe('formatDuration', () => {
  it('shows minutes and seconds, and hours when needed', () => {
    expect(formatDuration(0)).toBe('00:00');
    expect(formatDuration(65_000)).toBe('01:05');
    expect(formatDuration(3_661_000)).toBe('1:01:01');
    expect(formatDuration(-500)).toBe('00:00');
  });
});

describe('assignmentStatusLabel', () => {
  it('translates the attempt states', () => {
    expect(assignmentStatusLabel('pending')).toBe('Pendiente');
    expect(assignmentStatusLabel('in_progress')).toBe('En progreso');
    expect(assignmentStatusLabel('completed')).toBe('Completada');
    expect(assignmentStatusLabel('expired')).toBe('Vencida');
  });
});

describe('isSurveyFinished', () => {
  const now = Date.parse('2026-06-01T12:00:00.000Z');

  it('accepts a manually closed survey', () => {
    expect(isSurveyFinished('closed', '2026-12-31T00:00:00.000Z', now)).toBe(true);
  });

  it('accepts a published survey after its end time', () => {
    expect(isSurveyFinished('published', '2026-06-01T11:59:59.000Z', now)).toBe(true);
    expect(isSurveyFinished('published', '2026-06-01T12:00:01.000Z', now)).toBe(false);
  });

  it('never reports a draft as finished', () => {
    expect(isSurveyFinished('draft', '2020-01-01T00:00:00.000Z', now)).toBe(false);
  });
});
