import type { AnswerResult, QuestionResult } from './models';

export function statusLabel(status: string): string {
  switch (status) {
    case 'draft':
      return 'Borrador';
    case 'published':
      return 'Publicada';
    case 'closed':
      return 'Cerrada';
    default:
      return status;
  }
}

export function assignmentStatusLabel(status: string): string {
  switch (status) {
    case 'pending':
      return 'Pendiente';
    case 'in_progress':
      return 'En progreso';
    case 'completed':
      return 'Completada';
    case 'expired':
      return 'Vencida';
    default:
      return status;
  }
}

export function reportStatusLabel(status: string): string {
  switch (status) {
    case 'completed':
      return 'Completada';
    case 'expired':
      return 'Vencida con respuestas';
    default:
      return 'Sin responder';
  }
}

export function isSurveyFinished(
  status: string,
  endAt: string,
  now: number = Date.now(),
): boolean {
  if (status === 'closed') {
    return true;
  }
  return status === 'published' && Date.parse(endAt) <= now;
}

export function formatDate(value: string | null | undefined): string {
  if (!value) {
    return '—';
  }
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) {
    return value;
  }
  return new Intl.DateTimeFormat('es-MX', {
    dateStyle: 'medium',
    timeStyle: 'short',
  }).format(date);
}

/// Convierte un instante ISO a un valor aceptado por `input[type=datetime-local]`.
export function toDateTimeLocal(value: string | null | undefined): string {
  if (!value) {
    return '';
  }
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) {
    return '';
  }
  const local = new Date(date.getTime() - date.getTimezoneOffset() * 60_000);
  return local.toISOString().slice(0, 16);
}

/// Interpreta `datetime-local` como hora local y devuelve el instante ISO en UTC.
export function fromDateTimeLocal(value: string): string | null {
  if (!value) {
    return null;
  }
  const date = new Date(value);
  return Number.isNaN(date.getTime()) ? null : date.toISOString();
}

export function isSurveyEditable(
  status: string,
  endAt: string,
  now: number = Date.now(),
): boolean {
  return status !== 'closed' && Date.parse(endAt) > now;
}

export function isSurveyAssignable(
  status: string,
  endAt: string,
  now: number = Date.now(),
): boolean {
  return status === 'published' && Date.parse(endAt) > now;
}

export function percentage(count: number, total: number): number {
  return total === 0 ? 0 : Math.round((count / total) * 100);
}

export function formatDuration(milliseconds: number): string {
  const total = Math.max(0, Math.floor(milliseconds / 1000));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const seconds = total % 60;
  const pad = (value: number) => value.toString().padStart(2, '0');
  return hours > 0
    ? `${hours}:${pad(minutes)}:${pad(seconds)}`
    : `${pad(minutes)}:${pad(seconds)}`;
}

export function answerText(
  question: QuestionResult,
  answer: AnswerResult | undefined,
): string {
  if (!answer) {
    return 'Sin respuesta';
  }
  if (question.kind === 'short_text' || question.kind === 'long_text') {
    const value = answer.value_text?.trim() ?? '';
    return value === '' ? 'Sin respuesta' : value;
  }
  const labels = question.options
    .filter((option) => answer.option_ids.includes(option.id))
    .map((option) => option.label);
  return labels.length === 0 ? 'Sin respuesta' : labels.join('; ');
}
