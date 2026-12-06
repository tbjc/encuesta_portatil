import {
  Component,
  ElementRef,
  OnInit,
  computed,
  inject,
  signal,
  viewChild,
} from '@angular/core';
import { FormsModule } from '@angular/forms';
import { ActivatedRoute, Router, RouterLink } from '@angular/router';

import { ApiError, api } from '../core/api';
import {
  formatDate,
  fromDateTimeLocal,
  isSurveyFinished,
  statusLabel,
  toDateTimeLocal,
} from '../core/format';
import type {
  SurveyDetail,
  SurveyInput,
  SurveyQuestionDetail,
} from '../core/models';

type QuestionKind =
  | 'single_choice'
  | 'multiple_choice'
  | 'short_text'
  | 'long_text';

interface QuestionDraft {
  kind: QuestionKind;
  prompt: string;
  help_text: string;
  is_required: boolean;
  options: string[];
}

const KINDS: { value: QuestionKind; label: string }[] = [
  { value: 'short_text', label: 'Texto corto' },
  { value: 'long_text', label: 'Texto largo' },
  { value: 'single_choice', label: 'Opción única' },
  { value: 'multiple_choice', label: 'Opción múltiple' },
];

@Component({
  selector: 'app-survey-form',
  imports: [FormsModule, RouterLink],
  templateUrl: './survey-form.page.html',
})
export class SurveyFormPage implements OnInit {
  private readonly route = inject(ActivatedRoute);
  private readonly router = inject(Router);
  private readonly heading = viewChild<ElementRef<HTMLHeadingElement>>('heading');

  readonly surveyId = Number(this.route.snapshot.paramMap.get('id'));
  readonly isEdit = Number.isInteger(this.surveyId) && this.surveyId > 0;
  readonly kinds = KINDS;

  readonly detail = signal<SurveyDetail | null>(null);
  readonly loading = signal(this.isEdit);
  readonly saving = signal(false);
  readonly busyAction = signal<'publish' | 'close' | null>(null);
  readonly error = signal<string | null>(null);
  readonly notice = signal<string | null>(null);
  readonly confirmingPublish = signal(false);
  readonly confirmingClose = signal(false);

  title = '';
  description = '';
  startAt = '';
  endAt = '';
  questions: QuestionDraft[] = [];

  readonly canEdit = computed(() => {
    const detail = this.detail();
    if (!this.isEdit) {
      return true;
    }
    return (
      !!detail && detail.status !== 'closed' && Date.parse(detail.end_at) > Date.now()
    );
  });

  readonly canPublish = computed(() => {
    const detail = this.detail();
    return (
      !!detail &&
      detail.status !== 'closed' &&
      Date.parse(detail.end_at) > Date.now() &&
      detail.draft_version !== null
    );
  });

  readonly canClose = computed(() => this.detail()?.status === 'published');
  readonly canAssign = computed(() => {
    const detail = this.detail();
    return (
      !!detail &&
      detail.status === 'published' &&
      Date.parse(detail.end_at) > Date.now()
    );
  });
  readonly canSeeResults = computed(() => {
    const detail = this.detail();
    return !!detail && isSurveyFinished(detail.status, detail.end_at);
  });

  readonly statusLabel = statusLabel;
  readonly formatDate = formatDate;

  async ngOnInit(): Promise<void> {
    if (this.route.snapshot.queryParamMap.get('guardada') === '1') {
      this.notice.set('Cambios guardados. Revise el borrador y publíquelo cuando esté listo.');
    }

    if (this.isEdit) {
      await this.load();
    } else {
      this.initDefaults();
      this.focusHeading();
    }
  }

  isChoice(question: QuestionDraft): boolean {
    return question.kind === 'single_choice' || question.kind === 'multiple_choice';
  }

  onKindChange(question: QuestionDraft, kind: QuestionKind): void {
    question.kind = kind;
    if (this.isChoice(question) && question.options.length < 2) {
      question.options = ['Opción 1', 'Opción 2'];
    }
  }

  addQuestion(): void {
    this.questions.push({
      kind: 'short_text',
      prompt: '',
      help_text: '',
      is_required: false,
      options: [],
    });
  }

  removeQuestion(index: number): void {
    this.questions.splice(index, 1);
  }

  addOption(question: QuestionDraft): void {
    question.options.push('');
  }

  removeOption(question: QuestionDraft, index: number): void {
    question.options.splice(index, 1);
  }

  async save(): Promise<void> {
    if (this.saving()) {
      return;
    }
    this.error.set(null);
    this.notice.set(null);

    const input = this.buildInput();
    if (!input) {
      return;
    }

    this.saving.set(true);
    try {
      const result = this.isEdit
        ? await api<SurveyDetail>(`/surveys/${this.surveyId}`, {
            method: 'PUT',
            body: JSON.stringify(input),
          })
        : await api<SurveyDetail>('/surveys', {
            method: 'POST',
            body: JSON.stringify(input),
          });

      this.detail.set(result);
      if (!this.isEdit) {
        await this.router.navigate(['/encuestas', result.id, 'editar'], {
          queryParams: { guardada: 1 },
          replaceUrl: true,
        });
        return;
      }
      this.questions =
        (result.draft_version ?? result.current_version)?.questions.map(toDraft) ??
        this.questions;
      this.notice.set('Borrador guardado. Publíquelo cuando esté listo para responder.');
    } catch (error) {
      if (error instanceof ApiError && error.status === 401) {
        await this.router.navigate(['/login']);
        return;
      }
      this.error.set(messageOf(error, 'No se pudo guardar la encuesta.'));
    } finally {
      this.saving.set(false);
    }
  }

  async publish(): Promise<void> {
    if (this.busyAction()) {
      return;
    }
    this.busyAction.set('publish');
    this.error.set(null);
    try {
      this.detail.set(
        await api<SurveyDetail>(`/surveys/${this.surveyId}/publish`, {
          method: 'POST',
        }),
      );
      this.confirmingPublish.set(false);
      this.notice.set('Versión publicada. Ya puede asignar respondedores.');
    } catch (error) {
      this.error.set(messageOf(error, 'No se pudo publicar la encuesta.'));
    } finally {
      this.busyAction.set(null);
    }
  }

  async close(): Promise<void> {
    if (this.busyAction()) {
      return;
    }
    this.busyAction.set('close');
    this.error.set(null);
    try {
      this.detail.set(
        await api<SurveyDetail>(`/surveys/${this.surveyId}/close`, {
          method: 'POST',
        }),
      );
      this.confirmingClose.set(false);
      this.notice.set('Encuesta cerrada. No se aceptarán más respuestas.');
    } catch (error) {
      this.error.set(messageOf(error, 'No se pudo cerrar la encuesta.'));
    } finally {
      this.busyAction.set(null);
    }
  }

  private async load(): Promise<void> {
    this.loading.set(true);
    this.error.set(null);
    try {
      const detail = await api<SurveyDetail>(`/surveys/${this.surveyId}`);
      this.detail.set(detail);
      this.title = detail.title;
      this.description = detail.description ?? '';
      this.startAt = toDateTimeLocal(detail.start_at);
      this.endAt = toDateTimeLocal(detail.end_at);
      const source = detail.draft_version ?? detail.current_version;
      this.questions = source ? source.questions.map(toDraft) : [];
      this.focusHeading();
    } catch (error) {
      if (error instanceof ApiError && error.status === 401) {
        await this.router.navigate(['/login']);
        return;
      }
      this.error.set(messageOf(error, 'No se pudo cargar la encuesta.'));
    } finally {
      this.loading.set(false);
    }
  }

  private initDefaults(): void {
    const start = new Date();
    start.setMinutes(0, 0, 0);
    const end = new Date(start.getTime() + 7 * 24 * 60 * 60 * 1000);
    this.startAt = toDateTimeLocal(start.toISOString());
    this.endAt = toDateTimeLocal(end.toISOString());
    this.addQuestion();
  }

  private focusHeading(): void {
    setTimeout(() => this.heading()?.nativeElement.focus());
  }

  private buildInput(): SurveyInput | null {
    const title = this.title.trim();
    if (!title) {
      this.error.set('El título es obligatorio.');
      return null;
    }
    if (title.length > 200) {
      this.error.set('El título no puede superar 200 caracteres.');
      return null;
    }

    const start = fromDateTimeLocal(this.startAt);
    const end = fromDateTimeLocal(this.endAt);
    if (!start || !end) {
      this.error.set('Indique la fecha de inicio y la de fin.');
      return null;
    }
    if (Date.parse(end) <= Date.parse(start)) {
      this.error.set('La fecha de fin debe ser posterior a la de inicio.');
      return null;
    }

    if (this.questions.length === 0) {
      this.error.set('Agregue al menos una pregunta.');
      return null;
    }

    const questions: SurveyInput['questions'] = [];
    for (const [index, question] of this.questions.entries()) {
      const number = index + 1;
      const prompt = question.prompt.trim();
      if (!prompt) {
        this.error.set(`La pregunta ${number} necesita un texto.`);
        return null;
      }

      const labels = question.options
        .map((label) => label.trim())
        .filter((label) => label !== '')
        .map((label) => ({ label }));
      if (this.isChoice(question) && labels.length < 2) {
        this.error.set(`La pregunta ${number} necesita al menos dos opciones.`);
        return null;
      }

      questions.push({
        kind: question.kind,
        prompt,
        help_text: question.help_text.trim() || null,
        is_required: question.is_required,
        options: this.isChoice(question) ? labels : [],
      });
    }

    return {
      title,
      description: this.description.trim() || null,
      start_at: start,
      end_at: end,
      questions,
    };
  }
}

function isQuestionKind(value: string): value is QuestionKind {
  return KINDS.some((kind) => kind.value === value);
}

function toDraft(question: SurveyQuestionDetail): QuestionDraft {
  return {
    kind: isQuestionKind(question.kind) ? question.kind : 'short_text',
    prompt: question.prompt,
    help_text: question.help_text ?? '',
    is_required: question.is_required,
    options: question.options.map((option) => option.label),
  };
}

function messageOf(error: unknown, fallback: string): string {
  return error instanceof ApiError ? error.message : fallback;
}
