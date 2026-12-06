export type Role = 'administrator' | 'registrar' | 'respondent';

export interface AuthUser {
  id: number;
  username: string;
  display_name: string;
  roles: Role[];
  must_change_password: boolean;
  hide_countdown: boolean;
}

export interface LoginResponse {
  user: AuthUser;
  expires_at: string;
}

export interface PersonRef {
  id: number;
  username: string;
  display_name: string;
}

export interface SurveySummary {
  id: number;
  title: string;
  status: string;
  start_at: string;
  end_at: string;
  created_at: string;
  updated_at: string;
  created_by: PersonRef;
  current_version_number: number | null;
  has_draft: boolean;
}

export interface SurveyMeta {
  id: number;
  title: string;
  description: string | null;
  status: string;
  start_at: string;
  end_at: string;
  closed_at: string | null;
}

export interface AttemptCounts {
  total: number;
  completed: number;
  expired: number;
  unanswered: number;
}

export interface OptionResult {
  id: number;
  position: number;
  label: string;
  count: number;
}

export interface QuestionResult {
  id: number;
  position: number;
  kind: string;
  prompt: string;
  help_text: string | null;
  is_required: boolean;
  answered: number;
  options: OptionResult[];
}

export interface VersionResults {
  id: number;
  version_number: number;
  title: string;
  published_at: string | null;
  questions: QuestionResult[];
}

export interface AnswerResult {
  question_id: number;
  value_text: string | null;
  option_ids: number[];
  saved_at: string;
}

export interface AttemptResult {
  id: number;
  attempt_number: number;
  version_id: number;
  version_number: number;
  respondent: PersonRef;
  assigned_by: PersonRef;
  status: string;
  report_status: string;
  assigned_at: string;
  started_at: string | null;
  completed_at: string | null;
  expired_at: string | null;
  submitted_at: string | null;
  answers: AnswerResult[];
}

export interface ResultsResponse {
  survey: SurveyMeta;
  server_time: string;
  scope: string;
  counts: AttemptCounts;
  versions: VersionResults[];
  attempts: AttemptResult[];
}

export interface MyAssignmentSummary {
  id: number;
  survey: SurveyMeta;
  attempt_number: number;
  status: string;
  can_answer: boolean;
  assigned_at: string;
  started_at: string | null;
  completed_at: string | null;
  expired_at: string | null;
}

export interface MyOption {
  id: number;
  position: number;
  label: string;
}

export interface MyAnswer {
  value_text: string | null;
  option_ids: number[];
  saved_at: string;
}

export interface MyQuestion {
  id: number;
  position: number;
  kind: 'single_choice' | 'multiple_choice' | 'short_text' | 'long_text' | string;
  prompt: string;
  help_text: string | null;
  is_required: boolean;
  options: MyOption[];
  answer: MyAnswer | null;
}

export interface MyAssignmentDetail {
  id: number;
  survey: SurveyMeta;
  survey_version_id: number;
  version_number: number;
  attempt_number: number;
  status: string;
  can_answer: boolean;
  server_time: string;
  assigned_at: string;
  started_at: string | null;
  completed_at: string | null;
  expired_at: string | null;
  questions: MyQuestion[];
}

export interface SavedAnswer {
  assignment_id: number;
  question_id: number;
  saved_at: string;
  status: string;
}

export interface SubmitResult {
  assignment_id: number;
  status: string;
  submitted_at: string;
}

export interface SurveyOptionDetail {
  id: number;
  position: number;
  label: string;
}

export interface SurveyQuestionDetail {
  id: number;
  position: number;
  kind: string;
  prompt: string;
  help_text: string | null;
  is_required: boolean;
  options: SurveyOptionDetail[];
}

export interface SurveyVersionDetail {
  id: number;
  version_number: number;
  status: string;
  title: string;
  description: string | null;
  published_at: string | null;
  created_at: string;
  questions: SurveyQuestionDetail[];
}

export interface SurveyDetail {
  id: number;
  title: string;
  description: string | null;
  status: string;
  start_at: string;
  end_at: string;
  created_at: string;
  updated_at: string;
  published_at: string | null;
  closed_at: string | null;
  created_by: PersonRef;
  current_version: SurveyVersionDetail | null;
  draft_version: SurveyVersionDetail | null;
}

export interface SurveyInput {
  title: string;
  description: string | null;
  start_at: string;
  end_at: string;
  questions: SurveyQuestionInput[];
}

export interface SurveyQuestionInput {
  kind: string;
  prompt: string;
  help_text: string | null;
  is_required: boolean;
  options: { label: string }[];
}

export interface AssignmentDto {
  id: number;
  survey: {
    id: number;
    title: string;
    status: string;
    start_at: string;
    end_at: string;
  };
  survey_version_id: number;
  version_number: number;
  respondent: PersonRef;
  assigned_by: PersonRef;
  attempt_number: number;
  status: string;
  effective_status: string;
  assigned_at: string;
  started_at: string | null;
  completed_at: string | null;
  expired_at: string | null;
}

export interface CreatedRespondent {
  id: number;
  username: string;
  display_name: string;
  must_change_password: boolean;
}
