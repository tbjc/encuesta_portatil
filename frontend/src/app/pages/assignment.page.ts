import {
  Component,
  ElementRef,
  OnDestroy,
  OnInit,
  computed,
  inject,
  signal,
  viewChild,
} from '@angular/core';
import { ActivatedRoute, Router, RouterLink } from '@angular/router';

import { ApiError, api } from '../core/api';
import { AuthService } from '../core/auth.service';
import { assignmentStatusLabel, formatDate, formatDuration, statusLabel } from '../core/format';
import type {
  MyAssignmentDetail,
  MyQuestion,
  SavedAnswer,
  SubmitResult,
} from '../core/models';

type SaveState = 'pending' | 'saving' | 'saved' | 'error';

interface LocalAnswer {
  value_text: string;
  option_ids: number[];
}

const TEXT_DEBOUNCE_MS = 700;

@Component({
  selector: 'app-assignment',
  imports: [RouterLink],
  templateUrl: './assignment.page.html',
})
export class AssignmentPage implements OnInit, OnDestroy {
  private readonly route = inject(ActivatedRoute);
  private readonly router = inject(Router);
  private readonly auth = inject(AuthService);
  private readonly heading = viewChild<ElementRef<HTMLHeadingElement>>('heading');

  readonly assignmentId = Number(this.route.snapshot.paramMap.get('id'));

  readonly data = signal<MyAssignmentDetail | null>(null);
  readonly loading = signal(true);
  readonly error = signal<string | null>(null);
  readonly notice = signal<string | null>(null);
  readonly submitError = signal<string | null>(null);

  readonly answers = signal<Record<number, LocalAnswer>>({});
  readonly saveStates = signal<Record<number, SaveState>>({});
  readonly expired = signal(false);
  readonly confirmingSubmit = signal(false);
  readonly submitting = signal(false);
  readonly remainingMs = signal(0);

  readonly editable = computed(() => (this.data()?.can_answer ?? false) && !this.expired());
  readonly showCountdown = computed(() => this.auth.user()?.hide_countdown !== true);
  readonly remainingLabel = computed(() => formatDuration(this.remainingMs()));
  readonly readOnlyMessage = computed(() => {
    const data = this.data();
    if (!data || this.editable()) {
      return null;
    }
    if (data.status === 'completed') {
      return 'Sus respuestas fueron enviadas. Esta vista es de solo lectura.';
    }
    if (data.status === 'expired' || this.expired()) {
      return 'El plazo terminó. Sus respuestas guardadas se conservan y no admiten cambios.';
    }
    return 'La encuesta no está abierta para responder en este momento.';
  });

  readonly statusLabel = assignmentStatusLabel;
  readonly surveyStatusLabel = statusLabel;
  readonly formatDate = formatDate;

  private clockOffset = 0;
  private clock: ReturnType<typeof setInterval> | undefined;
  private readonly timers = new Map<number, ReturnType<typeof setTimeout>>();
  private readonly queues = new Map<number, Promise<void>>();
  private readonly dirty = new Set<number>();

  async ngOnInit(): Promise<void> {
    await this.load();
  }

  ngOnDestroy(): void {
    this.stopClock();
    for (const timer of this.timers.values()) {
      clearTimeout(timer);
    }
    this.timers.clear();
  }

  answerOf(question: MyQuestion): LocalAnswer {
    return this.answers()[question.id] ?? { value_text: '', option_ids: [] };
  }

  isSelected(question: MyQuestion, optionId: number): boolean {
    return this.answerOf(question).option_ids.includes(optionId);
  }

  maxLength(question: MyQuestion): number {
    return question.kind === 'short_text' ? 1000 : 20000;
  }

  describedBy(question: MyQuestion): string {
    return question.help_text
      ? `help-${question.id} save-${question.id}`
      : `save-${question.id}`;
  }

  readAnswer(question: MyQuestion): string {
    const answer = this.answerOf(question);
    if (question.kind === 'short_text' || question.kind === 'long_text') {
      return answer.value_text.trim() || 'Sin respuesta';
    }
    const labels = question.options
      .filter((option) => answer.option_ids.includes(option.id))
      .map((option) => option.label);
    return labels.length === 0 ? 'Sin respuesta' : labels.join('; ');
  }

  onOptionChange(question: MyQuestion, optionId: number, checked: boolean): void {
    if (!this.editable()) {
      return;
    }
    const current = this.answerOf(question);
    const optionIds =
      question.kind === 'single_choice'
        ? checked
          ? [optionId]
          : []
        : checked
          ? [...new Set([...current.option_ids, optionId])]
          : current.option_ids.filter((id) => id !== optionId);

    this.updateAnswer(question.id, { ...current, option_ids: optionIds });
    void this.save(question);
  }

  onTextChange(question: MyQuestion, value: string): void {
    this.updateAnswer(question.id, { ...this.answerOf(question), value_text: value });
    this.scheduleTextSave(question);
  }

  onTextBlur(question: MyQuestion): void {
    const timer = this.timers.get(question.id);
    if (timer !== undefined) {
      clearTimeout(timer);
      this.timers.delete(question.id);
    }
    if (this.dirty.has(question.id)) {
      void this.save(question);
    }
  }

  saveStateLabel(questionId: number): string {
    switch (this.saveStates()[questionId]) {
      case 'pending':
        return 'Cambios sin guardar…';
      case 'saving':
        return 'Guardando…';
      case 'saved':
        return 'Guardado en el servidor.';
      case 'error':
        return 'No se pudo guardar. Se reintentará al modificar o salir del campo.';
      default:
        return '';
    }
  }

  async onSubmit(event: Event): Promise<void> {
    event.preventDefault();
    if (this.confirmingSubmit()) {
      await this.submit();
      return;
    }
    this.submitError.set(null);
    this.confirmingSubmit.set(true);
  }

  async submit(): Promise<void> {
    if (this.submitting() || !this.editable()) {
      return;
    }
    this.submitting.set(true);
    this.submitError.set(null);
    try {
      await this.flushPending();
      if (!this.editable()) {
        return;
      }
      if (Object.values(this.saveStates()).includes('error')) {
        this.submitError.set(
          'Hay respuestas que no se pudieron guardar. Corrija la conexión e intente de nuevo.',
        );
        return;
      }

      await api<SubmitResult>(`/my/assignments/${this.assignmentId}/submit`, {
        method: 'POST',
      });
      this.confirmingSubmit.set(false);
      await this.load();
      this.notice.set('Sus respuestas fueron enviadas. Gracias.');
      setTimeout(() => this.heading()?.nativeElement.focus());
    } catch (error) {
      if (error instanceof ApiError && error.status === 401) {
        await this.router.navigate(['/login']);
        return;
      }
      this.submitError.set(
        error instanceof ApiError ? error.message : 'No se pudieron enviar sus respuestas.',
      );
    } finally {
      this.submitting.set(false);
    }
  }

  async load(): Promise<void> {
    if (!Number.isInteger(this.assignmentId) || this.assignmentId <= 0) {
      this.error.set('La asignación solicitada no es válida.');
      this.loading.set(false);
      return;
    }

    this.loading.set(true);
    this.error.set(null);
    try {
      const data = await api<MyAssignmentDetail>(
        `/my/assignments/${this.assignmentId}`,
      );
      this.data.set(data);
      this.answers.set(seedAnswers(data));
      this.saveStates.set({});
      this.expired.set(false);
      for (const timer of this.timers.values()) {
        clearTimeout(timer);
      }
      this.timers.clear();
      this.dirty.clear();
      this.clockOffset = Date.parse(data.server_time) - Date.now();
      this.startClock(data.survey.end_at);
      setTimeout(() => this.heading()?.nativeElement.focus());
    } catch (error) {
      if (error instanceof ApiError && error.status === 401) {
        await this.router.navigate(['/login']);
        return;
      }
      this.error.set(
        error instanceof ApiError
          ? error.message
          : 'No se pudo cargar la asignación.',
      );
    } finally {
      this.loading.set(false);
    }
  }

  private updateAnswer(questionId: number, answer: LocalAnswer): void {
    this.answers.update((current) => ({ ...current, [questionId]: answer }));
    this.dirty.add(questionId);
    this.setSaveState(questionId, 'pending');
  }

  private scheduleTextSave(question: MyQuestion): void {
    const existing = this.timers.get(question.id);
    if (existing !== undefined) {
      clearTimeout(existing);
    }
    this.timers.set(
      question.id,
      setTimeout(() => {
        this.timers.delete(question.id);
        if (this.dirty.has(question.id) && this.editable()) {
          void this.save(question);
        }
      }, TEXT_DEBOUNCE_MS),
    );
  }

  private save(question: MyQuestion): Promise<void> {
    const snapshot = { ...this.answerOf(question) };
    const previous = this.queues.get(question.id) ?? Promise.resolve();
    const task = previous.then(() => this.doSave(question, snapshot));
    this.queues.set(
      question.id,
      task.catch(() => undefined),
    );
    return task.catch(() => undefined);
  }

  private async doSave(question: MyQuestion, snapshot: LocalAnswer): Promise<void> {
    if (!this.editable()) {
      return;
    }
    this.setSaveState(question.id, 'saving');
    try {
      await api<SavedAnswer>(
        `/my/assignments/${this.assignmentId}/answers/${question.id}`,
        {
          method: 'PUT',
          body: JSON.stringify({
            value_text: snapshot.value_text === '' ? null : snapshot.value_text,
            option_ids: snapshot.option_ids,
          }),
        },
      );

      const current = this.answerOf(question);
      if (
        current.value_text === snapshot.value_text &&
        sameOptions(current.option_ids, snapshot.option_ids)
      ) {
        this.dirty.delete(question.id);
        this.setSaveState(question.id, 'saved');
      } else {
        this.setSaveState(question.id, 'pending');
      }
    } catch (error) {
      if (error instanceof ApiError && error.status === 401) {
        await this.router.navigate(['/login']);
        return;
      }

      this.setSaveState(question.id, 'error');
      if (error instanceof ApiError && error.status === 409) {
        this.expired.set(true);
        await this.load();
        this.notice.set(error.message);
      } else {
        this.notice.set(
          'No se pudo guardar una respuesta. Revise la conexión; se reintentará al modificar o salir del campo.',
        );
      }
    }
  }

  private async flushPending(): Promise<void> {
    for (const [questionId, timer] of [...this.timers]) {
      clearTimeout(timer);
      this.timers.delete(questionId);
      const question = this.data()?.questions.find((item) => item.id === questionId);
      if (question && this.dirty.has(questionId) && this.editable()) {
        void this.save(question);
      }
    }
    await Promise.all([...this.queues.values()]);
  }

  private setSaveState(questionId: number, state: SaveState): void {
    this.saveStates.update((current) => ({ ...current, [questionId]: state }));
  }

  private startClock(endAt: string): void {
    this.stopClock();
    const deadline = Date.parse(endAt);
    const tick = () => {
      const remaining = deadline - (Date.now() + this.clockOffset);
      this.remainingMs.set(Math.max(0, remaining));
      if (remaining <= 0) {
        this.expired.set(true);
        this.stopClock();
        // Un cambio local sin guardar no debe mostrarse como parte del intento.
        if (this.dirty.size > 0) {
          void this.load();
        }
      }
    };
    tick();
    this.clock = setInterval(tick, 1000);
  }

  private stopClock(): void {
    if (this.clock !== undefined) {
      clearInterval(this.clock);
      this.clock = undefined;
    }
  }
}

function seedAnswers(data: MyAssignmentDetail): Record<number, LocalAnswer> {
  const answers: Record<number, LocalAnswer> = {};
  for (const question of data.questions) {
    answers[question.id] = {
      value_text: question.answer?.value_text ?? '',
      option_ids: question.answer?.option_ids ?? [],
    };
  }
  return answers;
}

function sameOptions(left: number[], right: number[]): boolean {
  if (left.length !== right.length) {
    return false;
  }
  const sortedLeft = [...left].sort((a, b) => a - b);
  const sortedRight = [...right].sort((a, b) => a - b);
  return sortedLeft.every((value, index) => value === sortedRight[index]);
}
