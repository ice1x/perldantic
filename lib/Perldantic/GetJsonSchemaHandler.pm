package Perldantic::GetJsonSchemaHandler;

use v5.36;

our $VERSION = '0.01';

# Called as a function, the handler generates the JSON Schema of a core schema.
use overload '&{}' => sub ($self, @) { $self->{generate} }, fallback => 1;

sub _new ($class, %args) { bless {%args}, $class }

sub mode ($self) { $self->{mode} }

sub resolve_ref_schema ($self, $json_schema) { $self->{resolve}->($json_schema) }

1;

__END__

=pod

=encoding UTF-8

=head1 NAME

Perldantic::GetJsonSchemaHandler - the handler of functions that customise a JSON Schema

=head1 SYNOPSIS

    package Person;
    use Perldantic;

    has name => (is => 'ro', isa => Str, required => 1);

    sub __get_pydantic_json_schema__ ($class, $core_schema, $handler) {
        my $json_schema = $handler->($core_schema);             # what Perldantic makes
        $json_schema = $handler->resolve_ref_schema($json_schema);
        $json_schema->{examples} = [{name => 'Ada'}];
        return $json_schema;
    }

    package main;
    my $schema = Person->model_json_schema;     # {..., examples => [{name => 'Ada'}]}

=head1 DESCRIPTION

Functions that customise a JSON Schema get a handler, as pydantic's get a
C<GetJsonSchemaHandler>. They are a model class's C<__get_pydantic_json_schema__> method (see
L<Perldantic::Model/model_json_schema>) and the C<pydantic_js_functions> and
C<pydantic_js_annotation_functions> in a core schema's C<metadata> (see L<Perldantic::FFI>).
Each takes the core schema and the handler, and returns the JSON Schema, usually what the handler
generates with changes. Functions in a list nest: each one's handler runs the ones before it.

The handler is a code reference: C<< $handler->($core_schema) >> returns the JSON Schema of a
core schema, as Perl data, and dies with what generating it raised (a L<Perldantic::Error>, or
the exception of a function it ran). It only works while the function it was given to runs;
later calls raise a L<Perldantic::UsageError>.

=head1 METHODS

=head2 mode

C<validation> or C<serialization>: the mode the JSON Schema is generated for.

=head2 resolve_ref_schema($json_schema)

The definition a C<< {'$ref' => ...} >> JSON Schema refers to; any other JSON Schema is returned as
it is. It is a copy: changing it changes the definition only when the function returns it (in
pydantic it is the definition itself). A reference to a definition that does not exist (yet)
raises a L<Perldantic::Error>.

=head1 SEE ALSO

L<Perldantic>, L<Perldantic::Model>, L<Perldantic::FFI>

=cut
